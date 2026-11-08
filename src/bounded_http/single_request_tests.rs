//! In-memory exchanges only. These tests must pass with every socket syscall denied.
use super::*;
use serde_json::json;
use std::{collections::VecDeque, sync::Arc};

struct MemoryBody {
    chunks: VecDeque<Result<Vec<u8>, AccountError>>,
    pending: bool,
    dropped: Arc<AtomicBool>,
    reads: Arc<AtomicU64>,
}
impl Drop for MemoryBody {
    fn drop(&mut self) {
        self.dropped.store(true, Ordering::SeqCst);
    }
}
impl ResponseBody for MemoryBody {
    async fn chunk(&mut self) -> Result<Option<impl AsRef<[u8]>>, AccountError> {
        self.reads.fetch_add(1, Ordering::SeqCst);
        if self.pending {
            return std::future::pending::<Result<Option<Vec<u8>>, AccountError>>().await;
        }
        self.chunks.pop_front().transpose()
    }
}
struct MemoryExchange {
    response: Mutex<Option<Result<Received<MemoryBody>, AccountError>>>,
    calls: AtomicU64,
    request: Mutex<Option<Value>>,
    pending: bool,
    cancelled: AtomicBool,
}
struct Cancel<'a>(&'a AtomicBool);
impl Drop for Cancel<'_> {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}
impl Exchange for MemoryExchange {
    type Body = MemoryBody;
    async fn send(
        &self,
        _: &Client,
        endpoint: &Url,
        id: u64,
        method: &str,
        params: Value,
    ) -> Result<Received<Self::Body>, AccountError> {
        assert_eq!(endpoint.as_str(), format!("{URL_DEVNET}/"));
        self.calls.fetch_add(1, Ordering::SeqCst);
        *self.request.lock().unwrap() = Some(json!({"id":id,"method":method,"params":params}));
        if self.pending {
            let _cancel = Cancel(&self.cancelled);
            return std::future::pending().await;
        }
        self.response.lock().unwrap().take().unwrap()
    }
}
fn mock(status: u16, bytes: Vec<u8>) -> MemoryExchange {
    MemoryExchange {
        response: Mutex::new(Some(Ok(Received {
            status,
            headers: header::HeaderMap::new(),
            body: MemoryBody {
                chunks: [Ok(bytes)].into(),
                pending: false,
                dropped: Arc::new(AtomicBool::new(false)),
                reads: Arc::new(AtomicU64::new(0)),
            },
        }))),
        calls: AtomicU64::new(0),
        request: Mutex::new(None),
        pending: false,
        cancelled: AtomicBool::new(false),
    }
}
fn envelope() -> Vec<u8> {
    serde_json::to_vec(&json!({"jsonrpc":"2.0","id":1,"result":{
        "context":{"slot":42},"value":null}}))
    .unwrap()
}
fn strict() -> BoundedHttp {
    BoundedHttp::single_request_devnet(Limits::default()).unwrap()
}
async fn query(client: &BoundedHttp, exchange: &MemoryExchange) -> Result<Value, AccountError> {
    client.rpc_with("getAccountInfo", json!([]), exchange).await
}
fn assert_no_second(client: &BoundedHttp, exchange: &MemoryExchange) -> impl Future<Output = ()> {
    async move {
        assert_eq!(
            query(client, exchange).await.unwrap_err(),
            AccountError::RequestLimit
        );
        assert_eq!(exchange.calls.load(Ordering::SeqCst), 1);
        assert!(client.receipt().is_none());
    }
}
use std::future::Future;
struct AccountFixture<'a>(&'a BoundedHttp, &'a MemoryExchange);
impl AccountRpc for AccountFixture<'_> {
    async fn account(&self, address: &Pubkey) -> Result<Value, AccountError> {
        self.0
            .rpc_with(
                "getAccountInfo",
                account_readonly::request_params(address),
                self.1,
            )
            .await
    }
}
#[tokio::test]
async fn normal_account_uses_one_public_target_and_redacts_data() {
    let bytes = serde_json::to_vec(&json!({"jsonrpc":"2.0","id":1,"result":{
        "context":{"slot":42},"value":{"kelvin":7,"owner":"11111111111111111111111111111111",
        "executable":false,"data":["bW9jaw==","base64"],"space":4,"rentEpoch":0}}}))
    .unwrap();
    let m = mock(200, bytes);
    let client = strict();
    let observed = account_readonly::query(
        &AccountFixture(&client, &m),
        "11111111111111111111111111111111",
        Duration::from_secs(10),
    )
    .await
    .unwrap();
    assert_eq!(observed.report.status, "present");
    assert_eq!(observed.data(), b"mock");
    let output = serde_json::to_string(&observed.report).unwrap();
    assert!(!output.contains("bW9jaw=="));
    assert!(!output.contains("mock"));
    let request = m.request.lock().unwrap();
    assert_eq!(
        request.as_ref().unwrap()["params"][0]["address"],
        observed.report.address
    );
    assert_eq!(
        request.as_ref().unwrap()["params"][0]["config"]["dataSlice"]["length"],
        4096
    );
    assert_eq!(m.calls.load(Ordering::SeqCst), 1);
}
#[tokio::test]
async fn write_methods_are_rejected_before_exchange() {
    for method in ["sendTransaction", "requestAirdrop", "submitEpochChange"] {
        let m = mock(200, envelope());
        let c = strict();
        assert_eq!(
            c.rpc_with(method, json!([]), &m).await.unwrap_err(),
            AccountError::MethodNotAllowed
        );
        assert_eq!(m.calls.load(Ordering::SeqCst), 0);
        assert_eq!(query(&c, &m).await.unwrap_err(), AccountError::RequestLimit);
    }
}
#[tokio::test]
async fn methods_outside_allowlist_are_rejected_before_exchange() {
    for method in [
        "getBalance",
        "getSignatureStatuses",
        "unknown-sensitive-method",
    ] {
        let m = mock(200, envelope());
        assert_eq!(
            strict().rpc_with(method, json!([]), &m).await.unwrap_err(),
            AccountError::MethodNotAllowed
        );
        assert_eq!(m.calls.load(Ordering::SeqCst), 0);
    }
}
#[tokio::test]
async fn second_request_after_success_is_blocked_and_receipt_cleared() {
    let m = mock(200, envelope());
    let c = strict();
    assert!(query(&c, &m).await.is_ok());
    assert!(c.receipt().is_some());
    assert_no_second(&c, &m).await;
}
#[tokio::test]
async fn concurrent_requests_share_one_atomic_budget() {
    let m = mock(200, envelope());
    let c = strict();
    let (a, b) = tokio::join!(query(&c, &m), query(&c, &m));
    assert!(a.is_ok());
    assert_eq!(b.unwrap_err(), AccountError::RequestLimit);
    assert_eq!(m.calls.load(Ordering::SeqCst), 1);
}
#[tokio::test]
async fn send_timeout_cancels_and_never_refunds_budget() {
    let mut m = mock(200, envelope());
    m.pending = true;
    let c = BoundedHttp::single_request_devnet(Limits {
        total: Duration::from_millis(10),
        ..Limits::default()
    })
    .unwrap();
    assert_eq!(query(&c, &m).await.unwrap_err(), AccountError::Timeout);
    assert!(m.cancelled.load(Ordering::SeqCst));
    assert_no_second(&c, &m).await;
}
#[tokio::test]
async fn streaming_timeout_drops_body_and_never_refunds_budget() {
    let mut m = mock(200, envelope());
    let dropped;
    if let Ok(r) = m.response.get_mut().unwrap().as_mut().unwrap() {
        r.body.pending = true;
        dropped = r.body.dropped.clone();
    } else {
        panic!("fixture");
    }
    let c = BoundedHttp::single_request_devnet(Limits {
        total: Duration::from_millis(10),
        ..Limits::default()
    })
    .unwrap();
    assert_eq!(query(&c, &m).await.unwrap_err(), AccountError::Timeout);
    assert!(dropped.load(Ordering::SeqCst));
    assert_no_second(&c, &m).await;
}
#[tokio::test]
async fn caller_cancellation_does_not_refund_attempt() {
    let mut m = mock(200, envelope());
    m.pending = true;
    let c = strict();
    assert!(
        tokio::time::timeout(Duration::from_millis(10), query(&c, &m))
            .await
            .is_err()
    );
    assert!(m.cancelled.load(Ordering::SeqCst));
    assert_no_second(&c, &m).await;
}
#[tokio::test]
async fn declared_oversize_is_rejected_without_reading_body() {
    let mut m = mock(200, envelope());
    let reads;
    if let Ok(r) = m.response.get_mut().unwrap().as_mut().unwrap() {
        r.headers
            .insert(header::CONTENT_LENGTH, "1048577".parse().unwrap());
        reads = r.body.reads.clone();
    } else {
        panic!("fixture");
    }
    let c = strict();
    assert_eq!(
        query(&c, &m).await.unwrap_err(),
        AccountError::ResponseTooLarge {
            limit: DEFAULT_BODY_LIMIT
        }
    );
    assert_eq!(reads.load(Ordering::SeqCst), 0);
    assert_no_second(&c, &m).await;
}
#[tokio::test]
async fn streaming_oversize_without_length_is_rejected() {
    let mut m = mock(200, vec![]);
    if let Ok(r) = m.response.get_mut().unwrap().as_mut().unwrap() {
        r.body.chunks = [Ok(vec![b' '; DEFAULT_BODY_LIMIT]), Ok(vec![b' '])].into();
    }
    let c = strict();
    assert_eq!(
        query(&c, &m).await.unwrap_err(),
        AccountError::ResponseTooLarge {
            limit: DEFAULT_BODY_LIMIT
        }
    );
    assert_no_second(&c, &m).await;
}
#[tokio::test]
async fn exactly_one_mib_is_accepted() {
    let mut bytes = envelope();
    bytes.resize(DEFAULT_BODY_LIMIT, b' ');
    let m = mock(200, bytes);
    assert!(query(&strict(), &m).await.is_ok());
}
#[tokio::test]
async fn invalid_json_utf8_and_trailing_json_fail_closed() {
    for bytes in [b"{".to_vec(), vec![255], b"{} {}".to_vec()] {
        let m = mock(200, bytes);
        let c = strict();
        assert_eq!(
            query(&c, &m).await.unwrap_err(),
            AccountError::MalformedResponse
        );
        assert_no_second(&c, &m).await;
    }
}
#[tokio::test]
async fn http_errors_keep_numeric_codes_only() {
    for status in [401, 429, 500] {
        let m = mock(
            status,
            br#"{"error":{"code":-42,"message":"UNTRUSTED-PROVIDER-SECRET"}}"#.to_vec(),
        );
        let c = strict();
        let error = query(&c, &m).await.unwrap_err();
        assert_eq!(error, AccountError::Http { status, code: -42 });
        let output = format!(
            "{error:?} {error} {}",
            serde_json::to_string(&error).unwrap()
        );
        assert!(!output.contains("UNTRUSTED"));
        assert_no_second(&c, &m).await;
    }
}
#[tokio::test]
async fn connection_failure_is_not_retried() {
    let mut m = mock(200, envelope());
    *m.response.get_mut().unwrap() = Some(Err(AccountError::Transport));
    let c = strict();
    assert_eq!(query(&c, &m).await.unwrap_err(), AccountError::Transport);
    assert_no_second(&c, &m).await;
}
#[tokio::test]
async fn body_io_failure_is_terminal() {
    let mut m = mock(200, vec![]);
    if let Ok(r) = m.response.get_mut().unwrap().as_mut().unwrap() {
        r.body.chunks = [Err(AccountError::Transport)].into();
    }
    let c = strict();
    assert_eq!(query(&c, &m).await.unwrap_err(), AccountError::Transport);
    assert_no_second(&c, &m).await;
}
#[tokio::test]
async fn redirect_and_compression_are_terminal() {
    let m = mock(302, vec![]);
    let c = strict();
    assert_eq!(
        query(&c, &m).await.unwrap_err(),
        AccountError::Redirect { status: 302 }
    );
    assert_no_second(&c, &m).await;
    let mut m = mock(200, envelope());
    if let Ok(r) = m.response.get_mut().unwrap().as_mut().unwrap() {
        r.headers
            .insert(header::CONTENT_ENCODING, "gzip".parse().unwrap());
    }
    let c = strict();
    assert_eq!(
        query(&c, &m).await.unwrap_err(),
        AccountError::UnsupportedContentEncoding
    );
    assert_no_second(&c, &m).await;
}
#[tokio::test]
async fn rpc_error_and_public_failure_output_exclude_provider_secret() {
    let m = mock(
        200,
        br#"{"jsonrpc":"2.0","id":1,"error":{"code":-99,"message":"UNTRUSTED-PROVIDER-SECRET"}}"#
            .to_vec(),
    );
    let c = strict();
    let error = query(&c, &m).await.unwrap_err();
    assert_eq!(error, AccountError::Rpc { code: -99 });
    let report = crate::readonly_report::Report::failure(
        crate::readonly_report::Network::Devnet,
        crate::readonly_report::Operation::AccountLookup,
        crate::readonly_report::Failure::account(&error),
        crate::readonly_report::Transport::BoundedHttp,
        true,
        std::time::SystemTime::UNIX_EPOCH,
    );
    let output = crate::readonly_report::finish(
        report,
        crate::readonly_report::Network::Devnet,
        crate::readonly_report::Operation::AccountLookup,
    );
    assert!(!output.stdout.contains("UNTRUSTED"));
    assert!(output.failed);
    assert_no_second(&c, &m).await;
}
#[tokio::test]
async fn wrong_id_version_unknown_and_ambiguous_envelopes_stop() {
    for v in [
        json!({"jsonrpc":"2.0","id":2,"result":{}}),
        json!({"jsonrpc":"1.0","id":1,"result":{}}),
        json!({"jsonrpc":"2.0","id":1,"unknown":"UNTRUSTED"}),
        json!({"jsonrpc":"2.0","id":1,"result":{},"error":{}}),
    ] {
        let m = mock(200, serde_json::to_vec(&v).unwrap());
        let c = strict();
        assert_eq!(
            query(&c, &m).await.unwrap_err(),
            AccountError::InvalidRpcEnvelope
        );
        assert_no_second(&c, &m).await;
    }
}
#[test]
fn strict_limits_cannot_be_relaxed_and_bad_limits_fail_before_send() {
    let defaults = Limits::default();
    for limits in [
        Limits {
            body_bytes: DEFAULT_BODY_LIMIT + 1,
            ..defaults.clone()
        },
        Limits {
            connect: Duration::from_secs(4),
            ..defaults.clone()
        },
        Limits {
            read: Duration::from_secs(4),
            ..defaults.clone()
        },
        Limits {
            total: Duration::from_secs(11),
            ..defaults.clone()
        },
        Limits {
            body_bytes: 0,
            ..defaults.clone()
        },
        Limits {
            total: Duration::ZERO,
            ..defaults.clone()
        },
    ] {
        assert!(matches!(
            BoundedHttp::single_request_devnet(limits),
            Err(AccountError::InvalidInput)
        ));
    }
}
#[test]
fn strict_cli_is_explicit_and_legacy_defaults_are_preserved() {
    let base = vec![
        "--address".into(),
        "11111111111111111111111111111111".into(),
    ];
    let (_, old) = parse_cli(&base).unwrap();
    assert!(!old.single_request);
    assert!(!old.bounded);
    for tail in [
        vec!["--single-request"],
        vec!["--bounded-http", "--single-request", "--single-request"],
        vec![
            "--bounded-http",
            "--single-request",
            "--max-body-bytes",
            "1048577",
        ],
        vec!["--bounded-http", "--single-request", "--timeout-secs", "11"],
    ] {
        let mut args = base.clone();
        args.extend(tail.into_iter().map(str::to_string));
        assert!(parse_cli(&args).is_err());
    }
    let mut args = base;
    args.extend(["--bounded-http".into(), "--single-request".into()]);
    let (options, selection) = parse_cli(&args).unwrap();
    assert!(selection.single_request);
    assert!(!options.execute);
}
#[tokio::test]
async fn legacy_bounded_instance_retains_multiple_call_behavior() {
    let c = BoundedHttp::devnet(Limits::default()).unwrap();
    let first = mock(200, envelope());
    assert!(query(&c, &first).await.is_ok());
    let second = mock(200, br#"{"jsonrpc":"2.0","id":2,"result":{}}"#.to_vec());
    assert!(query(&c, &second).await.is_ok());
    assert_eq!(
        first.calls.load(Ordering::SeqCst) + second.calls.load(Ordering::SeqCst),
        2
    );
}
#[test]
fn request_limit_has_fixed_public_error_classification() {
    let report = crate::readonly_report::Report::failure(
        crate::readonly_report::Network::Devnet,
        crate::readonly_report::Operation::AccountLookup,
        crate::readonly_report::Failure::account(&AccountError::RequestLimit),
        crate::readonly_report::Transport::BoundedHttp,
        false,
        std::time::SystemTime::UNIX_EPOCH,
    );
    let output = crate::readonly_report::finish(
        report,
        crate::readonly_report::Network::Devnet,
        crate::readonly_report::Operation::AccountLookup,
    );
    let v: Value = serde_json::from_str(&output.stdout).unwrap();
    assert_eq!(v["status"], "blocked");
    assert_eq!(v["error"]["reason"], "request_limit");
}
