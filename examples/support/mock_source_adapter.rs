//! OFFLINE MOCK ONLY. Simulated evidence is not TLS, credentials, signatures or real RPC authentication.
#[path = "audited_observation_save.rs"]
mod audited;
#[allow(dead_code)]
#[path = "../../src/offline_reports/mod.rs"]
mod reports;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::path::Path;
type R<T> = Result<T, &'static str>;
#[derive(Clone, Copy)]
pub enum Scenario {
    Registered,
    RegisteredSecond,
    UnknownSource,
    AuthFailure,
    AuthUnknown,
    Tampered,
    Malformed,
    UnknownFreshness,
    SelfClaimedAuth,
    WrongNetwork,
    WrongAddress,
    WrongMethod,
}
#[derive(Clone, Copy)]
enum SimulatedPeer {
    Passed,
    Failed,
    Unknown,
}
// Private fields prevent parsing a report's self-claimed authenticated flag as evidence.
pub struct Acquisition {
    bytes: Vec<u8>,
    source_id: &'static str,
    revision: u64,
    peer: SimulatedPeer,
    bound_hash: String,
    network: &'static str,
    method: &'static str,
    target: &'static str,
    completed: &'static str,
    data_policy: &'static str,
}
impl Acquisition {
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }
    pub(crate) fn identity(&self) -> (&'static str, u64, &'static str) {
        (self.source_id, self.revision, self.data_policy)
    }
}
pub fn produce(scenario: Scenario, revision: u64) -> Acquisition {
    let second = matches!(scenario, Scenario::RegisteredSecond);
    let raw = if second {
        include_bytes!("../../tests/fixtures/observation_metadata/synthetic-2.json").as_slice()
    } else {
        include_bytes!("../../tests/fixtures/observation_metadata/synthetic-1.json").as_slice()
    };
    let mut a = Acquisition {
        bytes: raw.to_vec(),
        source_id: "mock-rialo-source-v1",
        revision,
        peer: SimulatedPeer::Passed,
        bound_hash: hash(raw),
        network: "devnet",
        method: "getAccountInfo",
        target: "11111111111111111111111111111111",
        completed: if second {
            "1970-01-01T00:00:04.000Z"
        } else {
            "1970-01-01T00:00:02.000Z"
        },
        data_policy: if second {
            "synthetic-v2"
        } else {
            "synthetic-v1"
        },
    };
    match scenario {
        Scenario::UnknownSource => a.source_id = "unknown-test-source",
        Scenario::AuthFailure => a.peer = SimulatedPeer::Failed,
        Scenario::AuthUnknown => a.peer = SimulatedPeer::Unknown,
        Scenario::Malformed => {
            a.bytes = b"{".to_vec();
            a.bound_hash = hash(&a.bytes);
        }
        Scenario::Tampered
        | Scenario::UnknownFreshness
        | Scenario::SelfClaimedAuth
        | Scenario::WrongNetwork
        | Scenario::WrongAddress
        | Scenario::WrongMethod => {
            let mut v: Value = serde_json::from_slice(raw).expect("compiled fixture");
            match scenario {
                Scenario::Tampered => v["context"]["slot"] = json!(999),
                Scenario::UnknownFreshness => v["query_attempted"] = json!(false),
                Scenario::SelfClaimedAuth => {
                    v["authenticated"] = json!(true);
                    a.peer = SimulatedPeer::Failed;
                }
                Scenario::WrongNetwork => v["network"] = json!("testnet"),
                Scenario::WrongMethod => v["source"]["rpc_method"] = json!("sendTransaction"),
                Scenario::WrongAddress => {
                    v["data"]["address"] = json!("FAyTs54yLpZ4KRHot8dVpJaoJJAibwkfEi9ck3NjHVc6")
                }
                _ => {}
            }
            a.bytes = serde_json::to_vec(&v).expect("fixture serialization");
            // Authentic mock peer can still return invalid data. Those cases must reach format/gate rejection.
            if !matches!(scenario, Scenario::Tampered) {
                a.bound_hash = hash(&a.bytes);
            }
        }
        _ => {}
    }
    a
}
fn hash(b: &[u8]) -> String {
    format!("{:x}", Sha256::digest(b))
}
pub struct MockAdapter {
    policy: Value,
    revision: u64,
    revoked: bool,
}
impl MockAdapter {
    pub fn registered_fixture() -> Self {
        let p: Value = serde_json::from_str(include_str!(
            "../../tests/fixtures/mock_source/mock-provider-v1.json"
        ))
        .expect("compiled mock policy");
        assert_eq!(p["scope"], "offline_mock_only");
        assert_eq!(p["production_use_allowed"], false);
        Self {
            revision: p["revision"].as_u64().expect("revision"),
            policy: p,
            revoked: false,
        }
    }
    /// Test-policy state only. No production registration, keys or persistent credentials.
    pub fn apply_mock_revision(&mut self, revision: u64, revoked: bool) -> R<()> {
        if revision <= self.revision {
            return Err("mock_revision_must_increase");
        }
        self.revision = revision;
        self.revoked = revoked;
        Ok(())
    }
    pub(crate) fn authorize(&self, a: &Acquisition, now: &str, target: &str) -> R<()> {
        if self.policy["source_id"] != a.source_id {
            return Err("mock_source_unregistered");
        }
        if self.revoked {
            return Err("mock_source_revoked");
        }
        if a.revision != self.revision {
            return Err("mock_policy_revision_mismatch");
        }
        let n = reports::timestamp_millis(now).map_err(|_| "mock_invalid_evaluation_time")?;
        let from = reports::timestamp_millis(self.policy["valid_from_utc"].as_str().expect("from"))
            .expect("fixture time");
        let until =
            reports::timestamp_millis(self.policy["valid_until_utc"].as_str().expect("until"))
                .expect("fixture time");
        if n < from {
            return Err("mock_policy_not_yet_valid");
        }
        if n > until {
            return Err("mock_policy_expired");
        }
        match a.peer {
            SimulatedPeer::Failed => return Err("mock_authentication_failed"),
            SimulatedPeer::Unknown => return Err("mock_authentication_unknown"),
            SimulatedPeer::Passed => {}
        }
        if hash(&a.bytes) != a.bound_hash {
            return Err("mock_payload_binding_mismatch");
        }
        if !self.policy["accepted_data_policies"]
            .as_array()
            .is_some_and(|p| p.iter().any(|v| v == a.data_policy))
        {
            return Err("mock_metadata_binding_mismatch");
        }
        if self.policy["network"] != a.network
            || self.policy["method"] != a.method
            || self.policy["target"] != a.target
            || target != a.target
        {
            return Err("mock_metadata_binding_mismatch");
        }
        if let Ok(v) = serde_json::from_slice::<Value>(&a.bytes) {
            if v["network"] != a.network
                || v["data"]["address"] != a.target
                || v["source"]["rpc_method"] != a.method
                || v["observation_completed_at_utc"] != a.completed
            {
                return Err("mock_metadata_binding_mismatch");
            }
        }
        Ok(())
    }
    pub fn run(
        &self,
        a: &Acquisition,
        store: &Path,
        id: &str,
        now: &str,
        max: u64,
        target: &str,
    ) -> Value {
        self.run_with_hook(a, store, id, now, max, target, &|_| Ok(()))
    }
    pub fn run_with_hook(
        &self,
        a: &Acquisition,
        store: &Path,
        id: &str,
        now: &str,
        max: u64,
        target: &str,
        hook: &impl Fn(&str) -> R<()>,
    ) -> Value {
        let authorization = self.authorize(a, now, target);
        let admission = audited::MockAdmission {
            source_id: a.source_id,
            revision: self.revision,
            rejection: authorization.err(),
        };
        let mut out = audited::run_mock_with_hook(
            &a.bytes,
            store,
            id,
            now,
            max,
            target,
            a.data_policy,
            admission,
            hook,
        );
        out["adapter_scope"] = json!("OFFLINE_MOCK_ONLY");
        out["mock_source_id"] = json!(a.source_id);
        out["mock_policy_revision"] = json!(self.revision);
        out["mock_authentication"] = json!(if authorization.is_ok() {
            "SIMULATED_SUCCESS"
        } else {
            "SIMULATED_FAILURE_OR_UNKNOWN"
        });
        out["real_authentication_verified"] = json!(false);
        out["source_authentication"] = json!("UNVERIFIED");
        out["production_use_allowed"] = json!(false);
        out
    }
    pub fn inspect(store: &Path, now: &str, max: u64) -> Value {
        audited::inspect(store, now, max)
    }
}
