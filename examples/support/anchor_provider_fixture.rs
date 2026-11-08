//! No transport or credentials. Identities, authenticated-channel bit and time are injected TEST facts.
//! A fixture authorization success is NOT real Provider authentication.
#[path = "mock_external_anchor.rs"]
pub mod external;
use external::{ExternalAnchorReader, MockAdmin, MockExternalAnchor as Authority, Operation};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::Path;
type R<T> = Result<T, &'static str>;
#[derive(Clone, Copy)]
pub enum FixturePrincipal {
    Reader,
    Writer,
    Administrator,
    Unauthenticated,
    Impostor,
}
pub fn manage_fixture(
    authority: &mut Authority,
    principal: FixturePrincipal,
    revision: u64,
    request_id: &str,
    operation: Operation,
) -> R<String> {
    let admin_only = matches!(&operation, Operation::Register { .. } | Operation::Revoke);
    let allowed = matches!(principal, FixturePrincipal::Administrator)
        || (!admin_only && matches!(principal, FixturePrincipal::Writer));
    if !allowed {
        return Err("fixture_authorization_denied");
    }
    let admin = MockAdmin::for_test();
    let m = authority.plan(&admin, revision, request_id, operation)?;
    authority.apply(&admin, m)
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Audit {
    revision: u64,
    history_digest: String,
    last_request_id: String,
    event_count: usize,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Receipt {
    schema: u8,
    scope: String,
    production_use_allowed: bool,
    provider: String,
    namespace: String,
    request_id: String,
    request_tick: u64,
    revision: u64,
    expected_digest: String,
    audit: Audit,
}
pub struct FixtureRequest<'a> {
    pub request_id: &'a str,
    pub tick: u64,
    pub deadline_ms: u64,
}
/// All fields below are MOCK transport facts supplied out-of-band by the test harness.
/// Response JSON cannot assert its own verified transport or elapsed time.
pub struct FixtureExchange {
    pub origin_verified_by_harness: bool,
    pub elapsed_ms: u64,
    pub body: Option<Vec<u8>>,
}
fn audit(authority: &Authority) -> R<Audit> {
    serde_json::from_value(authority.audit_for_fixture()?).map_err(|_| "invalid_audit_evidence")
}
pub fn response_fixture(authority: &Authority, request: &FixtureRequest) -> R<Vec<u8>> {
    let r = Receipt {
        schema: 1,
        scope: "OFFLINE_PROVIDER_CONTRACT_FIXTURE".into(),
        production_use_allowed: false,
        provider: "fixture-provider".into(),
        namespace: "fixture-anchor".into(),
        request_id: request.request_id.into(),
        request_tick: request.tick,
        revision: authority.revision()?,
        expected_digest: authority.expected_digest("fixture-anchor")?,
        audit: audit(authority)?,
    };
    serde_json::to_vec(&r).map_err(|_| "receipt_encode_failed")
}
fn verify(
    authority: &Authority,
    principal: FixturePrincipal,
    req: &FixtureRequest,
    exchange: &FixtureExchange,
) -> R<()> {
    if !matches!(
        principal,
        FixturePrincipal::Reader | FixturePrincipal::Writer | FixturePrincipal::Administrator
    ) {
        return Err("fixture_identity_rejected");
    }
    if req.request_id.is_empty()
        || req.request_id.len() > 64
        || req.deadline_ms == 0
        || req.deadline_ms > 10000
    {
        return Err("invalid_fixture_request");
    }
    if !exchange.origin_verified_by_harness {
        return Err("unverified_fixture_origin");
    }
    if exchange.elapsed_ms > req.deadline_ms {
        return Err("provider_deadline_exceeded");
    }
    let b = exchange.body.as_ref().ok_or("provider_no_response")?;
    if b.len() > 1048576 {
        return Err("provider_response_size_limit");
    }
    let r: Receipt = serde_json::from_slice(b).map_err(|_| "invalid_provider_receipt")?;
    if r.schema != 1
        || r.scope != "OFFLINE_PROVIDER_CONTRACT_FIXTURE"
        || r.production_use_allowed
        || r.provider != "fixture-provider"
        || r.namespace != "fixture-anchor"
    {
        return Err("invalid_provider_scope");
    }
    if r.request_id != req.request_id || r.request_tick != req.tick {
        return Err("provider_replay_or_wrong_request");
    }
    if r.revision != authority.revision()?
        || r.expected_digest != authority.expected_digest("fixture-anchor")?
    {
        return Err("stale_or_mismatched_provider_binding");
    }
    if r.audit != audit(authority)? || r.audit.revision != r.revision || r.audit.event_count == 0 {
        return Err("missing_or_mismatched_audit");
    }
    Ok(())
}
/// Evidence validation is immediately followed by existing authority/local/model/Registry guard.
/// No cached permit token or raw JSON is returned for a consumer to bypass those checks.
pub fn run_fixture(
    authority: &Authority,
    principal: FixturePrincipal,
    request: &FixtureRequest,
    exchange: &FixtureExchange,
    local: &external::durable::PersistentMockCounter,
    registry: &external::durable::model::registry::Registry,
    a: &external::durable::model::registry::verifier::adapter::Acquisition,
    store: &Path,
    id: &str,
    now: &str,
    max: u64,
    target: &str,
) -> Value {
    match verify(authority, principal, request, exchange) {
        Ok(()) => {
            let mut out = authority.run(
                "fixture-anchor",
                local,
                registry,
                a,
                store,
                id,
                now,
                max,
                target,
            );
            out["provider_contract_fixture_verified"] = json!(true);
            out["real_provider_authentication"] = json!("UNVERIFIED");
            out
        }
        Err(e) => {
            json!({"status":"blocked","reason":e,"consumer_invoked":false,"production_use_allowed":false,"provider_contract_fixture_verified":false,"real_provider_authentication":"UNVERIFIED"})
        }
    }
}
