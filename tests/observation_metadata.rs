use rialo_cdk::rpc::types::Pubkey;
use rialo_first::{
    account_readonly::{self, AccountError, AccountRpc},
    readonly_report::{
        self as report, Failure, Network, Operation, Report, Transport,
        observation::{Clock, Source, Tracking},
    },
};
use serde_json::{Value, json};
use std::{
    cell::Cell,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
struct Fixed {
    times: Vec<SystemTime>,
    index: Cell<usize>,
}
impl Fixed {
    fn new(ms: &[u64]) -> Self {
        Self {
            times: ms
                .iter()
                .map(|n| UNIX_EPOCH + Duration::from_millis(*n))
                .collect(),
            index: Cell::new(0),
        }
    }
}
impl Clock for Fixed {
    fn now(&self) -> SystemTime {
        let i = self.index.get();
        self.index.set(i + 1);
        self.times[i]
    }
}
struct Mock {
    present: bool,
    error: Option<AccountError>,
    slot: u64,
}
impl AccountRpc for Mock {
    async fn account(&self, _: &Pubkey) -> Result<Value, AccountError> {
        if let Some(e) = &self.error {
            return Err(match e {
                AccountError::Timeout => AccountError::Timeout,
                AccountError::Http { status, code } => AccountError::Http {
                    status: *status,
                    code: *code,
                },
                _ => AccountError::Rpc { code: -1 },
            });
        }
        Ok(
            json!({"context":{"slot":self.slot},"value":if self.present {json!({"kelvin":7,"owner":"11111111111111111111111111111111","executable":false,"data":["","base64"],"space":0,"rentEpoch":0})}else{Value::Null}}),
        )
    }
}
async fn observed(clock: &impl Clock, mock: Mock) -> Value {
    let mut tracking = Tracking::new(true, Source::AccountBounded);
    tracking.begin(clock);
    let result = account_readonly::query(
        &mock,
        "11111111111111111111111111111111",
        Duration::from_secs(1),
    )
    .await;
    tracking.complete(clock);
    let r = match result {
        Ok(o) => Report::account(
            Network::Devnet,
            &o.report,
            None,
            Transport::BoundedHttp,
            UNIX_EPOCH,
        ),
        Err(e) => Report::failure(
            Network::Devnet,
            Operation::AccountLookup,
            Failure::account(&e),
            Transport::BoundedHttp,
            true,
            UNIX_EPOCH,
        ),
    };
    serde_json::from_str(
        &report::finish(
            tracking.decorate(r, clock),
            Network::Devnet,
            Operation::AccountLookup,
        )
        .stdout,
    )
    .unwrap()
}
fn mock(present: bool, slot: u64) -> Mock {
    Mock {
        present,
        slot,
        error: None,
    }
}
#[tokio::test]
async fn success_interval_utc_and_creation() {
    let v = observed(&Fixed::new(&[1000, 2000, 3000]), mock(true, 42)).await;
    assert_eq!(v["observation_started_at_utc"], "1970-01-01T00:00:01.000Z");
    assert_eq!(
        v["observation_completed_at_utc"],
        "1970-01-01T00:00:02.000Z"
    );
    assert_eq!(v["record_created_at_utc"], "1970-01-01T00:00:03.000Z");
    assert_eq!(v["timestamp_utc"], v["record_created_at_utc"]);
    assert_eq!(v["status"], "success");
    assert_eq!(v["context"]["slot"], 42);
}
#[tokio::test]
async fn source_network_operation() {
    let v = observed(&Fixed::new(&[1, 2, 3]), mock(false, 9)).await;
    assert_eq!(v["source"]["endpoint"], "http://devnet.rialo.io:4100");
    assert_eq!(v["source"]["rpc_method"], "getAccountInfo");
    assert_eq!(v["source"]["transport"], "bounded_http");
    assert_eq!(v["network"], "devnet");
    assert_eq!(v["operation"], "account_lookup");
    assert_eq!(v["schema_version"], "1.0");
    assert_eq!(v["status"], "not_found");
}
#[tokio::test]
async fn rpc_error_times() {
    let mut m = mock(false, 0);
    m.error = Some(AccountError::Rpc { code: -1 });
    let v = observed(&Fixed::new(&[1, 2, 3]), m).await;
    assert_eq!(v["status"], "rpc_error");
    assert!(v["observation_completed_at_utc"].is_string());
    assert!(v["context"]["slot"].is_null());
}
#[tokio::test]
async fn timeout_times() {
    let mut m = mock(false, 0);
    m.error = Some(AccountError::Timeout);
    let v = observed(&Fixed::new(&[1, 2, 3]), m).await;
    assert_eq!(v["status"], "timeout");
    assert!(v["observation_started_at_utc"].is_string());
    assert!(v["observation_completed_at_utc"].is_string());
}
#[tokio::test]
async fn http_error_times() {
    let mut m = mock(false, 0);
    m.error = Some(AccountError::Http {
        status: 503,
        code: 0,
    });
    let v = observed(&Fixed::new(&[1, 2, 3]), m).await;
    assert_eq!(v["status"], "http_error");
    assert_eq!(v["error"]["http_status"], 503);
}
#[test]
fn unverified_no_fabricated_observation() {
    let t = Tracking::new(true, Source::StatusSdk);
    let v = serde_json::to_value(
        t.decorate(
            Report::unverified(
                Network::Devnet,
                Operation::TransactionStatus,
                Transport::Sdk,
                UNIX_EPOCH,
            ),
            &Fixed::new(&[3]),
        )
        .unwrap(),
    )
    .unwrap();
    assert!(v["observation_started_at_utc"].is_null());
    assert!(v["observation_completed_at_utc"].is_null());
    assert_eq!(v["source"]["rpc_method"], "getSignatureStatuses");
}
#[test]
fn legacy_shape_unchanged() {
    let t = Tracking::new(false, Source::AccountSdk);
    let clock = Fixed::new(&[]);
    let v = serde_json::to_value(
        t.decorate(
            Report::unverified(
                Network::Devnet,
                Operation::AccountLookup,
                Transport::Sdk,
                UNIX_EPOCH,
            ),
            &clock,
        )
        .unwrap(),
    )
    .unwrap();
    assert!(v.get("source").is_none());
    assert!(v.get("record_created_at_utc").is_none());
}
#[test]
fn clock_backwards_rejected() {
    let clock = Fixed::new(&[3, 1, 4]);
    let mut t = Tracking::new(true, Source::AccountSdk);
    t.begin(&clock);
    t.complete(&clock);
    assert!(
        t.decorate(
            Report::unverified(
                Network::Devnet,
                Operation::AccountLookup,
                Transport::Sdk,
                UNIX_EPOCH
            ),
            &clock
        )
        .is_err()
    );
}
#[test]
fn invalid_clock_rejected() {
    struct Before;
    impl Clock for Before {
        fn now(&self) -> SystemTime {
            UNIX_EPOCH - Duration::from_secs(1)
        }
    }
    let t = Tracking::new(true, Source::AccountSdk);
    assert!(
        t.decorate(
            Report::unverified(
                Network::Devnet,
                Operation::AccountLookup,
                Transport::Sdk,
                UNIX_EPOCH
            ),
            &Before
        )
        .is_err()
    );
}
#[test]
fn blocked_has_creation_and_source() {
    let t = Tracking::new(true, Source::AccountSdk);
    let v = serde_json::to_value(
        t.decorate(
            Report::failure(
                Network::Devnet,
                Operation::AccountLookup,
                Failure::blocked(),
                Transport::Sdk,
                false,
                UNIX_EPOCH,
            ),
            &Fixed::new(&[3]),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(v["status"], "blocked");
    assert!(v["source"].is_object());
    assert!(v["observation_started_at_utc"].is_null());
}
#[test]
fn optin_flags() {
    assert!(report::observation::split_flags(&["--observation-metadata".into()]).is_err());
    assert!(
        report::observation::split_flags(&[
            "--json".into(),
            "--observation-metadata".into(),
            "--observation-metadata".into()
        ])
        .is_err()
    );
}
#[test]
fn actual_cli_dry_metadata() {
    let p = std::process::Command::new(env!("CARGO_BIN_EXE_devnet_account"))
        .args([
            "--address",
            "11111111111111111111111111111111",
            "--bounded-http",
            "--json",
            "--observation-metadata",
        ])
        .output()
        .unwrap();
    assert!(p.status.success());
    let v: Value = serde_json::from_slice(&p.stdout).unwrap();
    assert_eq!(v["status"], "unverified");
    assert!(v["observation_started_at_utc"].is_null());
    assert_eq!(v["source"]["transport"], "bounded_http");
}
#[tokio::test]
async fn synthetic_pair_reproducible_and_observation_order() {
    let a = observed(&Fixed::new(&[1000, 2000, 9000]), mock(false, 1)).await;
    let b = observed(&Fixed::new(&[3000, 4000, 5000]), mock(true, 2)).await;
    let folder = std::env::temp_dir().join(format!("rialo-observation-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let pa = folder.join("a.json");
    let pb = folder.join("b.json");
    let ba = serde_json::to_vec(&a).unwrap();
    std::fs::write(&pa, &ba).unwrap();
    std::fs::write(&pb, serde_json::to_vec(&b).unwrap()).unwrap();
    let run = || {
        let p = std::process::Command::new(env!("CARGO_BIN_EXE_report_analysis"))
            .args(["--json", pb.to_str().unwrap(), pa.to_str().unwrap()])
            .output()
            .unwrap();
        assert!(p.status.success());
        p.stdout
    };
    let x = run();
    assert_eq!(x, run());
    let v: Value = serde_json::from_slice(&x).unwrap();
    let c = &v["comparisons"][0];
    assert_eq!(c["before"]["status"], "not_found");
    assert_eq!(c["after"]["status"], "success");
    assert_eq!(c["before"]["context_slot"], 1);
    assert_eq!(c["after"]["context_slot"], 2);
    assert_eq!(c["from"], a["observation_completed_at_utc"]);
    assert_eq!(std::fs::read(&pa).unwrap(), ba);
    let mut missing = a.clone();
    missing.as_object_mut().unwrap().remove("source");
    std::fs::write(&pa, serde_json::to_vec(&missing).unwrap()).unwrap();
    let p = std::process::Command::new(env!("CARGO_BIN_EXE_report_analysis"))
        .args(["--json", pa.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(p.status.code(), Some(2));
    std::fs::remove_dir_all(&folder).unwrap();
}
#[tokio::test]
async fn saved_synthetic_fixtures_match_mock_generation() {
    for (i, (times, present, slot)) in [
        (vec![1000, 2000, 9000], false, 1),
        (vec![3000, 4000, 5000], true, 2),
    ]
    .iter()
    .enumerate()
    {
        let actual = observed(&Fixed::new(times), mock(*present, *slot)).await;
        let text = if i == 0 {
            include_str!("fixtures/observation_metadata/synthetic-1.json")
        } else {
            include_str!("fixtures/observation_metadata/synthetic-2.json")
        };
        assert_eq!(actual, serde_json::from_str::<Value>(text).unwrap());
    }
}
#[test]
fn metadata_validation_and_legacy_separation() {
    let dir = std::env::temp_dir().join(format!("rialo-meta-validation-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let a: Value = serde_json::from_str(include_str!(
        "fixtures/observation_metadata/synthetic-1.json"
    ))
    .unwrap();
    let pa = dir.join("a.json");
    let pb = dir.join("b.json");
    std::fs::write(&pa, serde_json::to_vec(&a).unwrap()).unwrap();
    let mut old = a.clone();
    for k in [
        "source",
        "observation_started_at_utc",
        "observation_completed_at_utc",
        "record_created_at_utc",
    ] {
        old.as_object_mut().unwrap().remove(k);
    }
    std::fs::write(&pb, serde_json::to_vec(&old).unwrap()).unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_report_analysis"))
        .args(["--json", pa.to_str().unwrap(), pb.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(output.status.success());
    let v: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert!(
        v["comparisons"]
            .as_array()
            .unwrap()
            .iter()
            .all(|c| c["comparable"] == false)
    );
    for bad in [
        json!({"observation_completed_at_utc":"invalid"}),
        json!({"source":null}),
        json!({"observation_completed_at_utc":"1970-01-01T00:00:00.000Z"}),
    ] {
        let mut v = a.clone();
        for (k, x) in bad.as_object().unwrap() {
            v[k] = x.clone();
        }
        std::fs::write(&pa, serde_json::to_vec(&v).unwrap()).unwrap();
        let p = std::process::Command::new(env!("CARGO_BIN_EXE_report_analysis"))
            .args(["--json", pa.to_str().unwrap()])
            .output()
            .unwrap();
        assert_eq!(p.status.code(), Some(2));
    }
    let p = std::process::Command::new(env!("CARGO_BIN_EXE_devnet_status"))
        .args(["--json", "--observation-metadata"])
        .output()
        .unwrap();
    assert_eq!(p.status.code(), Some(2));
    let v: Value = serde_json::from_slice(&p.stdout).unwrap();
    assert!(v["observation_started_at_utc"].is_null());
    assert_eq!(v["source"]["rpc_method"], "getSignatureStatuses");
    std::fs::remove_dir_all(dir).unwrap();
}
