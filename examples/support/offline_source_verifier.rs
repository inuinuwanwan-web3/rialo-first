//! Offline-only registry and admission verifier. No real credentials, TLS or state proofs.
#[path = "mock_source_adapter.rs"]
pub mod adapter;
#[path = "audited_observation_save.rs"]
mod audited;
#[path = "gated_report_analysis.rs"]
mod gate;
use adapter::{Acquisition, MockAdapter};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::BTreeMap, path::Path};
type R<T> = Result<T, &'static str>;
pub const FIXTURE: &[u8] = include_bytes!("../../tests/fixtures/mock_source/mock-provider-v1.json");
// Struct deserialization rejects duplicate keys, missing fields and wrong types.
#[derive(Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Registration {
    mock_policy_id: String,
    scope: String,
    source_id: String,
    revision: u64,
    valid_from_utc: String,
    valid_until_utc: String,
    network: String,
    method: String,
    target: String,
    accepted_data_policies: Vec<String>,
    authentication_scheme: String,
    production_use_allowed: bool,
}
#[derive(Default)]
pub struct Verifier {
    sources: BTreeMap<String, MockAdapter>,
}
impl Verifier {
    /// Restore only a validated offline registry record. No real-source trust is established.
    pub(crate) fn restore_mock(revision: u64, revoked: bool) -> R<Self> {
        if revision == 0 || (revoked && revision == 1) {
            return Err("invalid_registry_revision");
        }
        let mut verifier = Self::default();
        verifier.register_mock(FIXTURE)?;
        if revision > 1 {
            verifier
                .sources
                .values_mut()
                .next()
                .unwrap()
                .apply_mock_revision(revision, revoked)?;
        }
        Ok(verifier)
    }
    /// Only the compiled synthetic policy is trusted. Caller JSON cannot establish real trust.
    pub fn register_mock(&mut self, bytes: &[u8]) -> R<()> {
        if bytes.len() > 4096 {
            return Err("registration_size_limit");
        }
        let p: Registration = serde_json::from_slice(bytes).map_err(|_| "invalid_registration")?;
        let expected: Registration = serde_json::from_slice(FIXTURE).expect("compiled fixture");
        if p != expected {
            return Err("untrusted_mock_registration");
        }
        if self.sources.contains_key(&p.source_id) {
            return Err("duplicate_registration");
        }
        self.sources
            .insert(p.source_id, MockAdapter::registered_fixture());
        Ok(())
    }
    /// Monotonic revision and revocation use the existing adapter. No un-revoke API.
    /// Registry is process-local; this is not a durable production revocation authority.
    pub fn revoke(&mut self, source: &str, revision: u64) -> R<()> {
        self.sources
            .get_mut(source)
            .ok_or("verifier_source_unregistered")?
            .apply_mock_revision(revision, true)
    }
    pub fn verify(&self, a: &Acquisition, now: &str, max_age_ms: u64, target: &str) -> R<()> {
        let (source, _, policy) = a.identity();
        let adapter = self
            .sources
            .get(source)
            .ok_or("verifier_source_unregistered")?;
        adapter.authorize(a, now, target)?;
        gate::validate_fixture(a.bytes(), now, max_age_ms, target, policy).map_err(|v| {
            if v["reason"] == "gate_denied" {
                "verifier_freshness_denied"
            } else if v["reason"] == "invalid_json" {
                "invalid_json"
            } else {
                "verifier_data_validation_failed"
            }
        })?;
        Ok(())
    }
    pub fn run(
        &self,
        a: &Acquisition,
        store: &Path,
        id: &str,
        now: &str,
        max_age_ms: u64,
        target: &str,
    ) -> Value {
        let checked = self.verify(a, now, max_age_ms, target);
        let (source, revision, policy) = a.identity();
        // Reuse durable rejection audit, atomic save, duplicate lock and existing consumer.
        let mut out = audited::run_mock_with_hook(
            a.bytes(),
            store,
            id,
            now,
            max_age_ms,
            target,
            policy,
            audited::MockAdmission {
                source_id: source,
                revision,
                rejection: checked.err(),
            },
            &|_| Ok(()),
        );
        out["verifier_scope"] = json!("OFFLINE_MOCK_ONLY");
        out["verifier_decision"] = json!(if checked.is_ok() {
            "MOCK_VERIFIED"
        } else {
            "REJECTED"
        });
        out["verifier_reason"] = json!(checked.err());
        // Separate evidence levels: mock authentication never verifies a real peer or ledger.
        out["mock_authentication_verified"] = json!(checked.is_ok());
        for key in [
            "transport_peer_verified",
            "producer_attestation_verified",
            "ledger_identity_verified",
            "state_proof_verified",
            "real_authentication_verified",
            "production_use_allowed",
        ] {
            out[key] = json!(false);
        }
        out
    }
}
