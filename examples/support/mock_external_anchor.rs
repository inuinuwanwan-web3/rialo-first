//! OFFLINE authority fixture. Logical separation only, no independent hardware/service trust.
//! Parent-retained authority digest is mandatory; restoring it with all files defeats protection.
#[path = "persistent_mock_nv_counter.rs"]
pub mod durable;
use durable::{
    PersistentMockCounter as Disk,
    model::{
        MockNvCounterAnchor,
        registry::{Registry, Store},
    },
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{collections::HashSet, path::Path};
type R<T> = Result<T, &'static str>;
const DATA: &str = "authority.json";
fn hash(b: &[u8]) -> String {
    format!("{:x}", Sha256::digest(b))
}
fn pin(bytes: &[u8]) -> String {
    Disk::candidate_pin(bytes)
}
/// Opaque MOCK management capability, freely minted by tests; NOT real authentication.
pub struct MockAdmin(());
impl MockAdmin {
    pub fn for_test() -> Self {
        Self(())
    }
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "kind", deny_unknown_fields)]
pub enum Operation {
    Register { snapshot: Vec<u8> },
    Prepare { snapshot: Vec<u8> },
    Commit { update_id: String },
    Abort { update_id: String },
    Revoke,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Event {
    revision: u64,
    request_id: String,
    operation: Operation,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct History {
    scope: String,
    production_use_allowed: bool,
    namespace: String,
    events: Vec<Event>,
}
struct View {
    revision: u64,
    head: Option<Vec<u8>>,
    pending: Option<(String, Vec<u8>)>,
    revoked: bool,
}
fn view(h: &History) -> R<View> {
    if h.scope != "OFFLINE_EXTERNAL_ANCHOR_MOCK"
        || h.production_use_allowed
        || h.namespace != "fixture-anchor"
        || h.events.len() > 128
    {
        return Err("invalid_authority_scope");
    }
    let mut v = View {
        revision: 0,
        head: None,
        pending: None,
        revoked: false,
    };
    let mut ids = HashSet::new();
    for e in &h.events {
        if v.revoked {
            return Err("revoked_anchor");
        }
        if e.revision != v.revision.checked_add(1).ok_or("revision_overflow")? {
            return Err("invalid_authority_revision");
        }
        if e.request_id.is_empty()
            || e.request_id.len() > 64
            || !e
                .request_id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
            || !ids.insert(e.request_id.clone())
        {
            return Err("duplicate_or_invalid_request");
        }
        match &e.operation {
            Operation::Register { snapshot } => {
                if v.head.is_some() {
                    return Err("already_registered");
                }
                let (s, prev, a) = Disk::inspect_for_mock(snapshot)?;
                if s != 0 || prev.is_some() || a.counter() != 0 {
                    return Err("invalid_initial_binding");
                }
                v.head = Some(snapshot.clone());
            }
            Operation::Prepare { snapshot } => {
                let old = v.head.as_ref().ok_or("unregistered_anchor")?;
                if v.pending.is_some() {
                    return Err("update_pending");
                }
                let (seq, _, before) = Disk::inspect_for_mock(old)?;
                let (next, prev, after) = Disk::inspect_for_mock(snapshot)?;
                if seq.checked_add(1) != Some(next) || prev.as_deref() != Some(pin(old).as_str()) {
                    return Err("stale_snapshot");
                }
                before.validate_successor_for_test(&after)?;
                v.pending = Some((e.request_id.clone(), snapshot.clone()));
            }
            Operation::Commit { update_id } => {
                let (id, next) = v.pending.take().ok_or("no_pending_update")?;
                if &id != update_id {
                    return Err("intent_id_mismatch");
                }
                v.head = Some(next);
            }
            Operation::Abort { update_id } => {
                let (id, _) = v.pending.take().ok_or("no_pending_update")?;
                if &id != update_id {
                    return Err("intent_id_mismatch");
                }
            }
            Operation::Revoke => {
                if v.head.is_none() {
                    return Err("unregistered_anchor");
                }
                v.revoked = true;
                v.pending = None;
            }
        }
        v.revision = e.revision;
    }
    Ok(v)
}
fn decode(b: &[u8], expected: &str) -> R<History> {
    if b.len() > 1048576 {
        return Err("authority_size_limit");
    }
    if hash(b) != expected {
        return Err("authority_pin_mismatch");
    }
    let h: History = serde_json::from_slice(b).map_err(|_| "invalid_authority_json")?;
    view(&h)?;
    Ok(h)
}
pub struct Mutation {
    bytes: Vec<u8>,
    before: String,
}
impl Mutation {
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }
    pub fn expected_digest(&self) -> String {
        hash(&self.bytes)
    }
}
/// Read interface never mutates or reenrolls. All failures deny consumer admission.
pub trait ExternalAnchorReader {
    fn expected_digest(&self, namespace: &str) -> R<String>;
    fn revision(&self) -> R<u64>;
}
pub struct MockExternalAnchor {
    store: Store,
    tip: String,
}
impl MockExternalAnchor {
    pub fn initialize_for_test(path: &Path, _admin: &MockAdmin) -> R<String> {
        let s = Store::open(path, &[DATA, ".registry.pending", ".observation.lock"])?;
        if s.stage_present() || s.read_bytes(DATA)?.is_some() {
            return Err("authority_already_initialized");
        }
        let h = History {
            scope: "OFFLINE_EXTERNAL_ANCHOR_MOCK".into(),
            production_use_allowed: false,
            namespace: "fixture-anchor".into(),
            events: vec![],
        };
        s.atomic(DATA, &h, &|_| Ok(()))?;
        Ok(hash(
            &serde_json::to_vec(&h).map_err(|_| "authority_encode_failed")?,
        ))
    }
    pub fn open(path: &Path, expected_authority_digest: &str) -> R<Self> {
        let a = Self {
            store: Store::open(path, &[DATA, ".registry.pending", ".observation.lock"])?,
            tip: expected_authority_digest.into(),
        };
        a.history()?;
        Ok(a)
    }
    fn history(&self) -> R<History> {
        if self.store.stage_present() {
            return Err("authority_recovery_required");
        }
        decode(
            &self.store.read_bytes(DATA)?.ok_or("authority_missing")?,
            &self.tip,
        )
    }
    /// Pure plan before a child writes: test parent retains both before and candidate digests.
    pub fn plan(
        &self,
        _admin: &MockAdmin,
        expected_revision: u64,
        request_id: &str,
        operation: Operation,
    ) -> R<Mutation> {
        let mut h = self.history()?;
        let current = view(&h)?;
        if current.revision != expected_revision {
            return Err("stale_revision");
        }
        h.events.push(Event {
            revision: expected_revision
                .checked_add(1)
                .ok_or("revision_overflow")?,
            request_id: request_id.into(),
            operation,
        });
        view(&h)?;
        let bytes = serde_json::to_vec(&h).map_err(|_| "authority_encode_failed")?;
        if bytes.len() > 1048576 {
            return Err("authority_size_limit");
        }
        Ok(Mutation {
            bytes,
            before: self.tip.clone(),
        })
    }
    pub fn publish(
        &mut self,
        _admin: &MockAdmin,
        bytes: &[u8],
        approved_after: &str,
        hook: &impl Fn(&str) -> R<()>,
    ) -> R<()> {
        let old = self.history()?;
        let next = decode(bytes, approved_after)?;
        if next.events.len() != old.events.len() + 1
            || next.namespace != old.namespace
            || serde_json::to_vec(&next.events[..old.events.len()])
                .map_err(|_| "authority_encode_failed")?
                != serde_json::to_vec(&old.events).map_err(|_| "authority_encode_failed")?
        {
            return Err("authority_prefix_mismatch");
        }
        if serde_json::to_vec(&next).map_err(|_| "authority_encode_failed")? != bytes {
            return Err("noncanonical_authority");
        }
        self.store.atomic(DATA, &next, hook)?;
        self.tip = approved_after.into();
        Ok(())
    }
    pub fn apply(&mut self, admin: &MockAdmin, mutation: Mutation) -> R<String> {
        if mutation.before != self.tip {
            return Err("stale_authority_mutation");
        }
        let after = mutation.expected_digest();
        self.publish(admin, &mutation.bytes, &after, &|_| Ok(()))?;
        Ok(after)
    }
    /// Stage recovery can only use an approved tip retained BEFORE the failure. No self-hash trust.
    pub fn recover_stage(path: &Path, approved_tip: &str, _admin: &MockAdmin) -> R<()> {
        let s = Store::open(path, &[DATA, ".registry.pending", ".observation.lock"])?;
        decode(
            &s.read_bytes(DATA)?.ok_or("authority_missing")?,
            approved_tip,
        )?;
        if s.stage_present() {
            s.remove(".registry.pending")?;
        }
        Ok(())
    }
    // Offline contract evidence only, not a provider signature or authenticated audit receipt.
    pub(crate) fn audit_for_fixture(&self) -> R<Value> {
        let h = self.history()?;
        let v = view(&h)?;
        let last = h.events.last().ok_or("unregistered_anchor")?;
        Ok(
            json!({"revision":v.revision,"history_digest":self.tip,"last_request_id":last.request_id,"event_count":h.events.len()}),
        )
    }
    pub fn confirm_local_for_test(&self, namespace: &str, local: &Disk) -> R<MockNvCounterAnchor> {
        local.load(&self.expected_digest(namespace)?)
    }
    /// A pending update NEVER admits a consumer. Reconcile verifies local candidate before commit.
    pub fn reconcile_for_test(
        &mut self,
        admin: &MockAdmin,
        update_id: &str,
        local: &Disk,
        request: &str,
    ) -> R<String> {
        let h = self.history()?;
        let v = view(&h)?;
        if v.revoked {
            return Err("revoked_anchor");
        }
        let (id, next) = v.pending.ok_or("no_pending_update")?;
        if id != update_id {
            return Err("intent_id_mismatch");
        }
        local.load(&pin(&next))?;
        let m = self.plan(
            admin,
            v.revision,
            request,
            Operation::Commit {
                update_id: update_id.into(),
            },
        )?;
        self.apply(admin, m)
    }
    pub fn run(
        &self,
        namespace: &str,
        local: &Disk,
        registry: &Registry,
        a: &durable::model::registry::verifier::adapter::Acquisition,
        store: &Path,
        id: &str,
        now: &str,
        max: u64,
        target: &str,
    ) -> Value {
        match self.confirm_local_for_test(namespace, local) {
            Ok(anchor) => {
                let mut out = anchor.run(registry, a, store, id, now, max, target);
                out["external_anchor_scope"] = json!("OFFLINE_LOGICAL_AUTHORITY_ONLY");
                out
            }
            Err(e) => {
                json!({"status":"blocked","reason":e,"consumer_invoked":false,"production_use_allowed":false,"independent_production_anchor_verified":false})
            }
        }
    }
}
impl ExternalAnchorReader for MockExternalAnchor {
    fn expected_digest(&self, namespace: &str) -> R<String> {
        let h = self.history()?;
        if namespace != h.namespace {
            return Err("unknown_namespace");
        }
        let v = view(&h)?;
        if v.revoked {
            return Err("revoked_anchor");
        }
        if v.pending.is_some() {
            return Err("update_pending");
        }
        Ok(pin(&v.head.ok_or("unregistered_anchor")?))
    }
    fn revision(&self) -> R<u64> {
        Ok(view(&self.history()?)?.revision)
    }
}
