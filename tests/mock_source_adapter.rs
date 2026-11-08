#[path = "../examples/support/mock_source_adapter.rs"]
mod adapter;
use adapter::{MockAdapter, Scenario, produce};
use serde_json::Value;
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::PathBuf,
    process::{Command, Stdio},
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};
const NOW: &str = "1970-01-01T00:00:09.000Z";
const TARGET: &str = "11111111111111111111111111111111";
static NEXT: AtomicU64 = AtomicU64::new(0);
struct Dir(PathBuf);
impl Dir {
    fn new() -> Self {
        let p = std::env::temp_dir().join(format!(
            "rialo-mock-source-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        ));
        fs::create_dir(&p).unwrap();
        fs::set_permissions(&p, fs::Permissions::from_mode(0o700)).unwrap();
        Self(p)
    }
    fn store(&self) -> PathBuf {
        let p = self.0.join("store");
        if !p.exists() {
            fs::create_dir(&p).unwrap();
            fs::set_permissions(&p, fs::Permissions::from_mode(0o700)).unwrap();
        }
        p
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn run(d: &Dir, id: &str, s: Scenario) -> Value {
    MockAdapter::registered_fixture().run(&produce(s, 1), &d.store(), id, NOW, 7000, TARGET)
}
fn deny(v: &Value) {
    assert_ne!(v["status"], "complete");
    assert_eq!(v["consumer_invoked"], false);
    assert_eq!(v["production_use_allowed"], false);
    assert_eq!(v["real_authentication_verified"], false);
    assert_eq!(v["source_authentication"], "UNVERIFIED");
}
#[test]
fn normal_mock_source_full_pipeline() {
    let d = Dir::new();
    let v = run(&d, "r1", Scenario::Registered);
    assert_eq!(v["status"], "complete");
    assert_eq!(v["mock_authentication"], "SIMULATED_SUCCESS");
    assert_eq!(v["audit_record"]["mock_authentication"], "MOCK_PASSED");
    assert_eq!(v["audit_record"]["source_authentication"], "UNVERIFIED");
    assert_eq!(v["result"]["analysis"]["not_found"], 1);
    assert_eq!(v["production_use_allowed"], false);
    assert_eq!(v["real_authentication_verified"], false);
}
#[test]
fn unknown_source_rejected_and_audited() {
    let d = Dir::new();
    let v = run(&d, "r1", Scenario::UnknownSource);
    deny(&v);
    assert_eq!(v["reason"], "mock_source_unregistered");
    assert_eq!(v["audit_record"]["mock_authentication"], "MOCK_FAILED");
    assert!(!d.store().join("data/observation.json").exists());
}
#[test]
fn authentication_failed_never_consumer() {
    let d = Dir::new();
    let v = run(&d, "r1", Scenario::AuthFailure);
    deny(&v);
    assert_eq!(v["reason"], "mock_authentication_failed");
}
#[test]
fn authentication_unknown_never_consumer() {
    let d = Dir::new();
    let v = run(&d, "r1", Scenario::AuthUnknown);
    deny(&v);
    assert_eq!(v["reason"], "mock_authentication_unknown");
}
#[test]
fn self_claim_in_report_is_not_evidence() {
    let d = Dir::new();
    let v = run(&d, "r1", Scenario::SelfClaimedAuth);
    deny(&v);
    assert_eq!(v["reason"], "mock_authentication_failed");
}
#[test]
fn tampered_data_does_not_match_mock_evidence() {
    let d = Dir::new();
    let v = run(&d, "r1", Scenario::Tampered);
    deny(&v);
    assert_eq!(v["reason"], "mock_payload_binding_mismatch");
}
#[test]
fn stale_still_rejected_after_simulated_auth() {
    let d = Dir::new();
    let v = MockAdapter::registered_fixture().run(
        &produce(Scenario::Registered, 1),
        &d.store(),
        "r1",
        NOW,
        6999,
        TARGET,
    );
    deny(&v);
    assert_eq!(v["reason"], "age_limit_exceeded");
}
#[test]
fn unknown_freshness_denied() {
    let d = Dir::new();
    let v = run(&d, "r1", Scenario::UnknownFreshness);
    deny(&v);
    assert_eq!(v["reason"], "not_completed_observation");
}
#[test]
fn malformed_json_from_authenticated_mock_peer_denied() {
    let d = Dir::new();
    let v = run(&d, "r1", Scenario::Malformed);
    deny(&v);
    assert_eq!(v["mock_authentication"], "SIMULATED_SUCCESS");
    assert_eq!(v["reason"], "invalid_json");
}
#[test]
fn duplicate_input_never_analyzed_twice() {
    let d = Dir::new();
    run(&d, "r1", Scenario::Registered);
    let v = run(&d, "r2", Scenario::Registered);
    deny(&v);
    assert_eq!(v["reason"], "input_already_attempted");
}
#[test]
fn reused_run_id_never_replayed() {
    let d = Dir::new();
    run(&d, "r1", Scenario::Registered);
    let v = run(&d, "r1", Scenario::RegisteredSecond);
    deny(&v);
    assert_eq!(v["status"], "duplicate_id");
}
#[test]
fn revocation_denied_even_for_same_prior_data() {
    let d = Dir::new();
    run(&d, "r1", Scenario::Registered);
    let mut a = MockAdapter::registered_fixture();
    a.apply_mock_revision(2, true).unwrap();
    let v = a.run(
        &produce(Scenario::Registered, 2),
        &d.store(),
        "r2",
        NOW,
        7000,
        TARGET,
    );
    deny(&v);
    assert_eq!(v["reason"], "mock_source_revoked");
}
#[test]
fn mock_policy_update_requires_new_revision_and_evidence() {
    let d = Dir::new();
    let mut a = MockAdapter::registered_fixture();
    assert!(a.apply_mock_revision(1, false).is_err());
    a.apply_mock_revision(2, false).unwrap();
    let bad = a.run(
        &produce(Scenario::Registered, 1),
        &d.store(),
        "old",
        NOW,
        7000,
        TARGET,
    );
    deny(&bad);
    assert_eq!(bad["reason"], "mock_policy_revision_mismatch");
    let ok = a.run(
        &produce(Scenario::Registered, 2),
        &d.store(),
        "new",
        NOW,
        7000,
        TARGET,
    );
    assert_eq!(ok["status"], "complete");
    assert_eq!(ok["audit_record"]["mock_policy_revision"], 2);
}
#[test]
fn expired_policy_denied() {
    let d = Dir::new();
    let v = MockAdapter::registered_fixture().run(
        &produce(Scenario::Registered, 1),
        &d.store(),
        "r1",
        "1970-01-01T00:00:21.000Z",
        100000,
        TARGET,
    );
    deny(&v);
    assert_eq!(v["reason"], "mock_policy_expired");
}
#[test]
fn invalid_clock_denied_without_production_auth() {
    let d = Dir::new();
    let v = MockAdapter::registered_fixture().run(
        &produce(Scenario::Registered, 1),
        &d.store(),
        "r1",
        "invalid",
        7000,
        TARGET,
    );
    deny(&v);
    assert_eq!(v["reason"], "mock_invalid_evaluation_time");
}
#[test]
fn wrong_network_and_address_rejected() {
    for s in [Scenario::WrongNetwork, Scenario::WrongAddress] {
        let d = Dir::new();
        let v = run(&d, "r1", s);
        deny(&v);
        assert_eq!(v["reason"], "mock_metadata_binding_mismatch");
    }
}
#[test]
fn expected_target_must_match_evidence() {
    let d = Dir::new();
    let v = MockAdapter::registered_fixture().run(
        &produce(Scenario::Registered, 1),
        &d.store(),
        "r1",
        NOW,
        7000,
        "FAyTs54yLpZ4KRHot8dVpJaoJJAibwkfEi9ck3NjHVc6",
    );
    deny(&v);
    assert_eq!(v["reason"], "mock_metadata_binding_mismatch");
}
#[test]
fn audit_corruption_stops_pipeline() {
    let d = Dir::new();
    run(&d, "r1", Scenario::Registered);
    let p = d.store().join("audit.json");
    let mut v: Value = serde_json::from_slice(&fs::read(&p).unwrap()).unwrap();
    v["payload"]["records"][0]["reason"] = serde_json::json!("changed");
    fs::write(&p, serde_json::to_vec(&v).unwrap()).unwrap();
    let v = run(&d, "r2", Scenario::RegisteredSecond);
    deny(&v);
    assert_eq!(v["reason"], "audit_checksum_mismatch");
}
#[test]
fn partial_save_failure_preserves_existing() {
    let d = Dir::new();
    run(&d, "r1", Scenario::Registered);
    let before = fs::read(d.store().join("data/observation.json")).unwrap();
    let a = MockAdapter::registered_fixture();
    let v = a.run_with_hook(
        &produce(Scenario::RegisteredSecond, 1),
        &d.store(),
        "r2",
        NOW,
        7000,
        TARGET,
        &|point| {
            if point == "data_partial_write" {
                Err("synthetic_io_error")
            } else {
                Ok(())
            }
        },
    );
    deny(&v);
    assert_eq!(
        fs::read(d.store().join("data/observation.json")).unwrap(),
        before
    );
    let retry = run(&d, "r3", Scenario::RegisteredSecond);
    deny(&retry);
    assert_eq!(retry["reason"], "incomplete_previous_run");
}
#[test]
fn new_valid_observation_uses_existing_consumer() {
    let d = Dir::new();
    run(&d, "r1", Scenario::Registered);
    let v = run(&d, "r2", Scenario::RegisteredSecond);
    assert_eq!(v["status"], "complete");
    assert_eq!(v["result"]["analysis"]["success"], 1);
    assert_eq!(v["result"]["account_existence_verified"], false);
}
#[test]
fn source_fixture_not_modified() {
    let d = Dir::new();
    let p = std::path::Path::new("tests/fixtures/observation_metadata/synthetic-1.json");
    let b = fs::read(p).unwrap();
    run(&d, "r1", Scenario::Registered);
    assert_eq!(fs::read(p).unwrap(), b);
}
#[test]
#[ignore]
fn mock_crash_child() {
    let Some(p) = std::env::var_os("RIALO_MOCK_TEST_STORE") else {
        return;
    };
    let marker = PathBuf::from(std::env::var_os("RIALO_MOCK_TEST_MARKER").unwrap());
    let a = MockAdapter::registered_fixture();
    a.run_with_hook(
        &produce(Scenario::RegisteredSecond, 1),
        &PathBuf::from(p),
        "crash",
        NOW,
        7000,
        TARGET,
        &|point| {
            if point == "data_partial_write" {
                fs::write(&marker, b"ready").unwrap();
                loop {
                    std::thread::park();
                }
            }
            Ok(())
        },
    );
}
#[test]
fn actual_process_stop_in_mock_save_preserves_data() {
    let d = Dir::new();
    run(&d, "r1", Scenario::Registered);
    let before = fs::read(d.store().join("data/observation.json")).unwrap();
    let marker = d.0.join("marker");
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(["--ignored", "--exact", "mock_crash_child"])
        .env("RIALO_MOCK_TEST_STORE", d.store())
        .env("RIALO_MOCK_TEST_MARKER", &marker)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let start = Instant::now();
    while fs::read(&marker).ok().as_deref() != Some(b"ready") {
        if start.elapsed() > Duration::from_secs(10) {
            let _ = child.kill();
            let _ = child.wait();
            panic!("checkpoint unavailable");
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    child.kill().unwrap();
    child.wait().unwrap();
    assert_eq!(
        fs::read(d.store().join("data/observation.json")).unwrap(),
        before
    );
    assert_eq!(
        MockAdapter::inspect(&d.store(), NOW, 7000)["status"],
        "recovery_required"
    );
    let v = run(&d, "retry", Scenario::RegisteredSecond);
    deny(&v);
    assert_eq!(v["reason"], "incomplete_previous_run");
}
