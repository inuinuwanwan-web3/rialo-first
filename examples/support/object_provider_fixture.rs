//! S3-like OFFLINE contract, not an S3 emulator. Inventory/audit pin is a separate MOCK witness.
//! No actual network, credentials, timestamps, retention enforcement, or provider independence proved.
#[path = "anchor_provider_fixture.rs"]
pub mod provider;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::path::Path;
type R<T> = Result<T, &'static str>;
fn digest(b: &[u8]) -> String {
    format!("{:x}", Sha256::digest(b))
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Version {
    id: String,
    body: Vec<u8>,
    marker: bool,
    retain_until: u64,
    created: u64,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Audit {
    request_id: String,
    response_id: String,
    tick: u64,
    action: String,
    version: String,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Inventory {
    versions: Vec<Version>,
    audit: Vec<Audit>,
}
/// Contains synthetic bytes only; Clone intentionally permits whole-world rollback demonstrations.
#[derive(Clone)]
pub struct ObjectStoreFixture {
    inventory: Inventory,
    next: u64,
    requests: Vec<String>,
}
#[derive(Clone)]
pub struct Witness {
    version: String,
    body_digest: String,
    inventory_digest: String,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    scope: String,
    production_use_allowed: bool,
    version: String,
    body_digest: String,
    inventory: Inventory,
    request_id: String,
    response_id: String,
    response_tick: u64,
    provider_receipt: Vec<u8>,
}
impl ObjectStoreFixture {
    pub fn new() -> Self {
        Self {
            inventory: Inventory {
                versions: vec![],
                audit: vec![],
            },
            next: 0,
            requests: vec![],
        }
    }
    fn record(&mut self, request: &str, response: &str, tick: u64, action: &str, id: &str) {
        self.inventory.audit.push(Audit {
            request_id: request.into(),
            response_id: response.into(),
            tick,
            action: action.into(),
            version: id.into(),
        });
    }
    fn latest(&self) -> R<&Version> {
        self.inventory.versions.last().ok_or("object_missing")
    }
    pub fn put(
        &mut self,
        body: Vec<u8>,
        expected: Option<&str>,
        request: &str,
        response: &str,
        tick: u64,
        retain_until: u64,
    ) -> R<String> {
        if body.len() > 1048576
            || self.inventory.versions.len() >= 64
            || request.is_empty()
            || response.is_empty()
            || retain_until <= tick
        {
            return Err("invalid_fixture_write");
        }
        if self.requests.iter().any(|r| r == request) {
            return Err("duplicate_request_reconcile_required");
        }
        let current = self.inventory.versions.last().map(|v| v.id.as_str());
        if expected != current {
            return Err("conditional_write_conflict");
        }
        self.next = self.next.checked_add(1).ok_or("version_overflow")?;
        let id = format!("opaque-fixture-version-{}", self.next);
        self.inventory.versions.push(Version {
            id: id.clone(),
            body,
            marker: false,
            retain_until,
            created: tick,
        });
        self.requests.push(request.into());
        self.record(request, response, tick, "put", &id);
        Ok(id)
    }
    pub fn insert_marker_for_attack(&mut self, tick: u64) -> String {
        self.next += 1;
        let id = format!("opaque-marker-{}", self.next);
        self.inventory.versions.push(Version {
            id: id.clone(),
            body: vec![],
            marker: true,
            retain_until: 0,
            created: tick,
        });
        self.record("marker-attack", "marker-response", tick, "marker", &id);
        id
    }
    /// Models COMPLIANCE contract even for administrator, not actual provider enforcement.
    pub fn delete_version_for_fixture(
        &mut self,
        id: &str,
        tick: u64,
        administrator: bool,
    ) -> R<()> {
        if !administrator {
            return Err("delete_permission_denied");
        }
        let i = self
            .inventory
            .versions
            .iter()
            .position(|v| v.id == id)
            .ok_or("version_missing")?;
        let v = &self.inventory.versions[i];
        if !v.marker && tick < v.retain_until {
            return Err("retention_delete_denied");
        }
        self.inventory.versions.remove(i);
        self.record("delete-attack", "delete-response", tick, "delete", id);
        Ok(())
    }
    pub fn capture_witness_for_test(&self) -> R<Witness> {
        let v = self.latest()?;
        if v.marker {
            return Err("delete_marker_current");
        }
        Ok(Witness {
            version: v.id.clone(),
            body_digest: digest(&v.body),
            inventory_digest: digest(
                &serde_json::to_vec(&self.inventory).map_err(|_| "encode_failed")?,
            ),
        })
    }
    pub fn response(
        &self,
        version: &str,
        request_id: &str,
        response_id: &str,
        tick: u64,
        provider_receipt: Vec<u8>,
    ) -> R<Vec<u8>> {
        let v = self
            .inventory
            .versions
            .iter()
            .find(|v| v.id == version)
            .ok_or("version_missing")?;
        serde_json::to_vec(&Envelope {
            scope: "OFFLINE_OBJECT_PROVIDER_FIXTURE".into(),
            production_use_allowed: false,
            version: version.into(),
            body_digest: digest(&v.body),
            inventory: self.inventory.clone(),
            request_id: request_id.into(),
            response_id: response_id.into(),
            response_tick: tick,
            provider_receipt,
        })
        .map_err(|_| "encode_failed")
    }
}
#[derive(Clone, Copy)]
pub enum Fault {
    None,
    Timeout,
    Reset,
    Dns,
    Http(u16),
    PartialSuccess,
}
pub struct Exchange {
    pub fault: Fault,
    pub origin_verified_by_harness: bool,
    pub elapsed_ms: u64,
    pub connect_ms: u64,
    pub read_ms: u64,
    pub attempts: usize,
    pub retries: usize,
    pub redirected: bool,
    pub response_count: usize,
    pub body: Option<Vec<u8>>,
}
fn verify(
    w: &Witness,
    expected_snapshot: &str,
    req: &provider::FixtureRequest,
    e: &Exchange,
) -> R<Vec<u8>> {
    match e.fault {
        Fault::None => {}
        Fault::Timeout => return Err("timeout"),
        Fault::Reset => return Err("connection_reset"),
        Fault::Dns => return Err("dns_failure"),
        Fault::Http(_code) => return Err("http_error"),
        Fault::PartialSuccess => return Err("partial_success_reconcile_required"),
    }
    if !e.origin_verified_by_harness {
        return Err("unverified_origin");
    }
    if req.deadline_ms == 0
        || req.deadline_ms > 10000
        || e.elapsed_ms > req.deadline_ms
        || e.connect_ms > 3000
        || e.read_ms > 3000
    {
        return Err("deadline_exceeded");
    }
    if e.attempts == 0 || e.attempts > 4 || e.retries != 0 || e.redirected || e.response_count != 1
    {
        return Err("invalid_exchange_budget");
    }
    let b = e.body.as_ref().ok_or("empty_response")?;
    if b.is_empty() || b.len() > 1048576 {
        return Err("invalid_response_size");
    }
    let r: Envelope = serde_json::from_slice(b).map_err(|_| "malformed_response")?;
    if r.scope != "OFFLINE_OBJECT_PROVIDER_FIXTURE" || r.production_use_allowed {
        return Err("invalid_object_scope");
    }
    if r.request_id != req.request_id || r.response_id.is_empty() || r.response_tick != req.tick {
        return Err("stale_or_wrong_response");
    }
    if r.inventory.versions.len() > 64
        || r.inventory.audit.is_empty()
        || r.inventory.audit.len() > 256
    {
        return Err("missing_or_excessive_audit");
    }
    if digest(&serde_json::to_vec(&r.inventory).map_err(|_| "encode_failed")?) != w.inventory_digest
    {
        return Err("inventory_or_audit_mismatch");
    }
    let v = r.inventory.versions.last().ok_or("object_missing")?;
    if v.marker || r.version != v.id || r.version != w.version {
        return Err("stale_or_forged_version");
    }
    if v.created > req.tick || v.retain_until <= req.tick {
        return Err("retention_not_valid");
    }
    if digest(&v.body) != r.body_digest
        || r.body_digest != w.body_digest
        || r.body_digest != expected_snapshot
    {
        return Err("snapshot_digest_mismatch");
    }
    Ok(r.provider_receipt)
}
pub fn run_object_fixture(
    w: &Witness,
    request: &provider::FixtureRequest,
    exchange: &Exchange,
    authority: &provider::external::MockExternalAnchor,
    local: &provider::external::durable::PersistentMockCounter,
    registry: &provider::external::durable::model::registry::Registry,
    a: &provider::external::durable::model::registry::verifier::adapter::Acquisition,
    store: &Path,
    id: &str,
    now: &str,
    max: u64,
    target: &str,
) -> Value {
    use provider::external::ExternalAnchorReader;
    let result = authority
        .expected_digest("fixture-anchor")
        .and_then(|expected| verify(w, &expected, request, exchange));
    match result {
        Ok(body) => {
            let e = provider::FixtureExchange {
                origin_verified_by_harness: exchange.origin_verified_by_harness,
                elapsed_ms: exchange.elapsed_ms,
                body: Some(body),
            };
            provider::run_fixture(
                authority,
                provider::FixturePrincipal::Reader,
                request,
                &e,
                local,
                registry,
                a,
                store,
                id,
                now,
                max,
                target,
            )
        }
        Err(reason) => {
            json!({"status":"blocked","reason":reason,"consumer_invoked":false,"production_use_allowed":false,"independent_trust_root_established":false})
        }
    }
}
