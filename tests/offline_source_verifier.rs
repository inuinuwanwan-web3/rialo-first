#[path = "../examples/support/offline_source_verifier.rs"]
mod verifier;
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};
use verifier::{
    FIXTURE, Verifier,
    adapter::{Scenario, produce},
};
const NOW: &str = "1970-01-01T00:00:09.000Z";
const TARGET: &str = "11111111111111111111111111111111";
const SOURCE: &str = "mock-rialo-source-v1";
static NEXT: AtomicU64 = AtomicU64::new(0);
struct Store(PathBuf);
impl Store {
    fn new() -> Self {
        let p = std::env::temp_dir().join(format!(
            "rialo-verifier-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        ));
        fs::create_dir(&p).unwrap();
        fs::set_permissions(&p, fs::Permissions::from_mode(0o700)).unwrap();
        Self(p)
    }
}
impl Drop for Store {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn registered() -> Verifier {
    let mut v = Verifier::default();
    v.register_mock(FIXTURE).unwrap();
    v
}
fn rejected(s: Scenario, now: &str, max: u64, reason: &str) {
    let v = registered();
    let d = Store::new();
    let out = v.run(&produce(s, 1), &d.0, "r1", now, max, TARGET);
    assert_eq!(out["verifier_decision"], "REJECTED");
    assert_eq!(out["reason"], reason);
    assert_eq!(out["consumer_invoked"], false);
    assert_eq!(out["production_use_allowed"], false);
    assert_eq!(out["audit_record"]["reason"], reason);
    assert!(!d.0.join("data/observation.json").exists());
}
#[test]
fn successful_pipeline_and_separate_guarantees() {
    let d = Store::new();
    let out = registered().run(
        &produce(Scenario::Registered, 1),
        &d.0,
        "r1",
        NOW,
        7000,
        TARGET,
    );
    assert_eq!(out["status"], "complete");
    assert_eq!(out["consumer_invoked"], true);
    assert_eq!(out["mock_authentication_verified"], true);
    for k in [
        "transport_peer_verified",
        "producer_attestation_verified",
        "ledger_identity_verified",
        "state_proof_verified",
        "production_use_allowed",
    ] {
        assert_eq!(out[k], false);
    }
    assert_eq!(out["result"]["analysis"]["not_found"], 1);
    assert_eq!(out["audit_record"]["source_authentication"], "UNVERIFIED");
}
#[test]
fn empty_registry_denies_and_audits() {
    let d = Store::new();
    let o = Verifier::default().run(
        &produce(Scenario::Registered, 1),
        &d.0,
        "r1",
        NOW,
        7000,
        TARGET,
    );
    assert_eq!(o["reason"], "verifier_source_unregistered");
    assert_eq!(o["consumer_invoked"], false);
    assert_eq!(o["audit_record"]["reason"], o["reason"]);
}
#[test]
fn unknown_source() {
    rejected(
        Scenario::UnknownSource,
        NOW,
        7000,
        "verifier_source_unregistered",
    );
}
#[test]
fn expired() {
    rejected(
        Scenario::Registered,
        "1970-01-01T00:00:20.001Z",
        30000,
        "mock_policy_expired",
    );
}
#[test]
fn pre_epoch_time_rejected() {
    rejected(
        Scenario::Registered,
        "1969-12-31T23:59:59.999Z",
        30000,
        "mock_invalid_evaluation_time",
    );
}
#[test]
fn validity_boundary() {
    let v = registered();
    assert!(
        v.verify(
            &produce(Scenario::Registered, 1),
            "1970-01-01T00:00:20.000Z",
            18000,
            TARGET
        )
        .is_ok()
    );
}
#[test]
fn revoked_even_with_new_revision() {
    let mut v = registered();
    v.revoke(SOURCE, 2).unwrap();
    let d = Store::new();
    let o = v.run(
        &produce(Scenario::Registered, 2),
        &d.0,
        "r1",
        NOW,
        7000,
        TARGET,
    );
    assert_eq!(o["reason"], "mock_source_revoked");
    assert_eq!(o["consumer_invoked"], false);
    assert_eq!(o["audit_record"]["reason"], o["reason"]);
}
#[test]
fn revoke_requires_monotonic_revision() {
    let mut v = registered();
    assert!(v.revoke(SOURCE, 1).is_err());
    v.revoke(SOURCE, 2).unwrap();
    assert!(v.revoke(SOURCE, 2).is_err());
}
#[test]
fn unknown_revocation() {
    assert!(registered().revoke("unknown", 2).is_err());
}
#[test]
fn network_mismatch() {
    rejected(
        Scenario::WrongNetwork,
        NOW,
        7000,
        "mock_metadata_binding_mismatch",
    );
}
#[test]
fn address_mismatch() {
    rejected(
        Scenario::WrongAddress,
        NOW,
        7000,
        "mock_metadata_binding_mismatch",
    );
}
#[test]
fn method_mismatch() {
    rejected(
        Scenario::WrongMethod,
        NOW,
        7000,
        "mock_metadata_binding_mismatch",
    );
}
#[test]
fn expected_address_mismatch() {
    assert!(
        registered()
            .verify(&produce(Scenario::Registered, 1), NOW, 7000, "other")
            .is_err()
    );
}
#[test]
fn tampered() {
    rejected(
        Scenario::Tampered,
        NOW,
        7000,
        "mock_payload_binding_mismatch",
    );
}
#[test]
fn malformed() {
    rejected(Scenario::Malformed, NOW, 7000, "invalid_json");
}
#[test]
fn authentication_failure() {
    rejected(
        Scenario::AuthFailure,
        NOW,
        7000,
        "mock_authentication_failed",
    );
}
#[test]
fn authentication_unknown() {
    rejected(
        Scenario::AuthUnknown,
        NOW,
        7000,
        "mock_authentication_unknown",
    );
}
#[test]
fn self_claim_and_hash_do_not_authenticate() {
    rejected(
        Scenario::SelfClaimedAuth,
        NOW,
        7000,
        "mock_authentication_failed",
    );
}
#[test]
fn duplicate_registration() {
    let mut v = registered();
    assert_eq!(v.register_mock(FIXTURE), Err("duplicate_registration"));
    assert!(
        v.verify(&produce(Scenario::Registered, 1), NOW, 7000, TARGET)
            .is_ok()
    );
}
#[test]
fn invalid_registration() {
    for b in [b"{".as_slice(), b"{}", b"null", b"[]"] {
        assert!(Verifier::default().register_mock(b).is_err());
    }
}
#[test]
fn forged_policy() {
    let mut p: serde_json::Value = serde_json::from_slice(FIXTURE).unwrap();
    p["production_use_allowed"] = serde_json::json!(true);
    assert!(
        Verifier::default()
            .register_mock(&serde_json::to_vec(&p).unwrap())
            .is_err()
    );
}
#[test]
fn duplicate_registration_fields() {
    let s = String::from_utf8(FIXTURE.to_vec())
        .unwrap()
        .replacen('{', "{\"revision\":1,", 1);
    assert_eq!(
        Verifier::default().register_mock(s.as_bytes()),
        Err("invalid_registration")
    );
}
#[test]
fn oversized_registration() {
    assert_eq!(
        Verifier::default().register_mock(&vec![b' '; 4097]),
        Err("registration_size_limit")
    );
}
#[test]
fn stale() {
    rejected(Scenario::Registered, NOW, 6999, "verifier_freshness_denied");
}
#[test]
fn freshness_boundary() {
    assert!(
        registered()
            .verify(&produce(Scenario::Registered, 1), NOW, 7000, TARGET)
            .is_ok()
    );
}
#[test]
fn unknown_freshness() {
    rejected(
        Scenario::UnknownFreshness,
        NOW,
        7000,
        "verifier_freshness_denied",
    );
}
#[test]
fn future() {
    rejected(
        Scenario::Registered,
        "1970-01-01T00:00:01.999Z",
        7000,
        "verifier_freshness_denied",
    );
}
#[test]
fn invalid_clock() {
    rejected(
        Scenario::Registered,
        "invalid",
        7000,
        "mock_invalid_evaluation_time",
    );
}
#[test]
fn old_revision() {
    assert!(
        registered()
            .verify(&produce(Scenario::Registered, 2), NOW, 7000, TARGET)
            .is_err()
    );
}
#[test]
fn duplicate_input_not_forwarded() {
    let v = registered();
    let d = Store::new();
    let a = produce(Scenario::Registered, 1);
    assert_eq!(
        v.run(&a, &d.0, "r1", NOW, 7000, TARGET)["status"],
        "complete"
    );
    let o = v.run(&a, &d.0, "r2", NOW, 7000, TARGET);
    assert_eq!(o["reason"], "input_already_attempted");
    assert_eq!(o["consumer_invoked"], false);
}
#[test]
fn freshness_recomputed_on_reuse() {
    let v = registered();
    let a = produce(Scenario::Registered, 1);
    assert!(v.verify(&a, NOW, 7000, TARGET).is_ok());
    assert!(
        v.verify(&a, "1970-01-01T00:00:09.001Z", 7000, TARGET)
            .is_err()
    );
}
#[test]
fn audit_failure_never_success() {
    let v = registered();
    let d = Store::new();
    fs::write(d.0.join("audit.json"), b"invalid").unwrap();
    let o = v.run(
        &produce(Scenario::Registered, 1),
        &d.0,
        "r1",
        NOW,
        7000,
        TARGET,
    );
    assert_ne!(o["status"], "complete");
    assert_eq!(o["consumer_invoked"], false);
}
