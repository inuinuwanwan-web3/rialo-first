//! OFFLINE fixtures only. Durable disk is NOT an independent trust root.
//! Every load/recovery requires a digest retained OUTSIDE the restored files by the test parent.
#[path = "mock_nv_counter_anchor.rs"]
pub mod model;
use model::{MockNvCounterAnchor, registry::Store};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::Path;
type R<T> = Result<T, &'static str>;
const DATA: &str = "anchor.json";
const STAGE: &str = ".registry.pending"; // Reuse existing atomic writer's staging contract.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    version: u8,
    scope: String,
    production_use_allowed: bool,
    sequence: u64,
    previous_digest: Option<String>,
    anchor: MockNvCounterAnchor,
}
fn hash(b: &[u8]) -> String {
    format!("{:x}", Sha256::digest(b))
}
/// Opaque-to-files expected digest is only a MOCK parent authority, not authentication.
fn valid_hash(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|v| v.is_ascii_digit() || (b'a'..=b'f').contains(&v))
}
fn snapshot(bytes: &[u8], expected: &str) -> R<Snapshot> {
    if bytes.len() > 1048576 {
        return Err("anchor_size_limit");
    }
    if !valid_hash(expected) || hash(bytes) != expected {
        return Err("anchor_pin_mismatch");
    }
    let s: Snapshot = serde_json::from_slice(bytes).map_err(|_| "anchor_invalid_json")?;
    if s.version != 1
        || s.scope != "OFFLINE_PERSISTENT_COUNTER_MOCK"
        || s.production_use_allowed
        || (s.sequence == 0) != s.previous_digest.is_none()
        || s.previous_digest.as_ref().is_some_and(|v| !valid_hash(v))
    {
        return Err("anchor_invalid_scope");
    }
    s.anchor.validate_persisted_for_test()?;
    Ok(s)
}
pub struct PersistentMockCounter {
    store: Store,
}
impl PersistentMockCounter {
    pub fn open(path: &Path) -> R<Self> {
        Ok(Self {
            store: Store::open(path, &[DATA, STAGE, ".observation.lock"])?,
        })
    }
    fn bytes(&self) -> R<Vec<u8>> {
        self.store.read_bytes(DATA)?.ok_or("anchor_missing")
    }
    pub fn load(&self, expected: &str) -> R<MockNvCounterAnchor> {
        if self.store.stage_present() {
            return Err("anchor_recovery_required");
        }
        Ok(snapshot(&self.bytes()?, expected)?.anchor)
    }
    /// CAS relative to retained expected pin. Returns candidate bytes before any disk write so
    /// test parent may retain the intended next pin even if child dies before acknowledgment.
    pub fn candidate(&self, anchor: &MockNvCounterAnchor, previous: Option<&str>) -> R<Vec<u8>> {
        if self.store.stage_present() {
            return Err("anchor_recovery_required");
        }
        anchor.validate_persisted_for_test()?;
        let sequence = match previous {
            None => {
                if self.store.read_bytes(DATA)?.is_some() {
                    return Err("anchor_already_initialized");
                }
                0
            }
            Some(p) => {
                let before = snapshot(&self.bytes()?, p)?;
                before.anchor.validate_successor_for_test(anchor)?;
                before.sequence.checked_add(1).ok_or("sequence_overflow")?
            }
        };
        serde_json::to_vec(&Snapshot {
            version: 1,
            scope: "OFFLINE_PERSISTENT_COUNTER_MOCK".into(),
            production_use_allowed: false,
            sequence,
            previous_digest: previous.map(str::to_owned),
            anchor: anchor.clone(),
        })
        .map_err(|_| "anchor_encode_failed")
    }
    pub(crate) fn inspect_for_mock(bytes: &[u8]) -> R<(u64, Option<String>, MockNvCounterAnchor)> {
        let s = snapshot(bytes, &hash(bytes))?;
        Ok((s.sequence, s.previous_digest, s.anchor))
    }
    pub fn candidate_pin(bytes: &[u8]) -> String {
        hash(bytes)
    }
    /// Candidate is externally approved by the test parent; local file hashes alone grant nothing.
    /// No automatic retry, stale overwrite or reenrollment. Existing writer does fsync/rename.
    pub fn save(
        &self,
        bytes: &[u8],
        expected_before: Option<&str>,
        expected_after: &str,
        hook: &impl Fn(&str) -> R<()>,
    ) -> R<()> {
        if self.store.stage_present() {
            return Err("anchor_recovery_required");
        }
        let next = snapshot(bytes, expected_after)?;
        if serde_json::to_vec(&next).map_err(|_| "anchor_encode_failed")? != bytes {
            return Err("noncanonical_anchor");
        }
        let seq = match expected_before {
            Some(p) => {
                let before = snapshot(&self.bytes()?, p)?;
                before.anchor.validate_successor_for_test(&next.anchor)?;
                before.sequence.checked_add(1).ok_or("sequence_overflow")?
            }
            None => {
                if self.store.read_bytes(DATA)?.is_some() {
                    return Err("anchor_already_initialized");
                }
                0
            }
        };
        if next.sequence != seq || next.previous_digest.as_deref() != expected_before {
            return Err("stale_intent_rejected");
        }
        self.store.atomic(DATA, &next, hook)
    }
    /// Recovery may choose ONLY an independently approved before/after pin, never the hash
    /// self-reported by a suspect file. Clear abandoned staging only after committed data validates.
    pub fn recover_stage(&self, approved_committed_pin: &str) -> R<MockNvCounterAnchor> {
        let s = snapshot(&self.bytes()?, approved_committed_pin)?;
        if self.store.stage_present() {
            self.store.remove(STAGE)?;
        }
        Ok(s.anchor)
    }
}
