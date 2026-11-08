#[path = "../examples/support/mock_rollback_guard.rs"]
mod guard;
use guard::{
    MockAnchor,
    registry::{
        Registry,
        verifier::{
            FIXTURE,
            adapter::{Scenario, produce},
        },
    },
};
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};
const NOW: &str = "1970-01-01T00:00:09.000Z";
const TARGET: &str = "11111111111111111111111111111111";
static NEXT: AtomicU64 = AtomicU64::new(0);
struct D {
    root: PathBuf,
    data: PathBuf,
    witness: PathBuf,
    audit: PathBuf,
}
impl D {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "rialo-rollback-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        ));
        fs::create_dir(&root).unwrap();
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
        let data = root.join("data");
        let witness = root.join("witness");
        let audit = root.join("audit");
        for p in [&data, &witness, &audit] {
            fs::create_dir(p).unwrap();
            fs::set_permissions(p, fs::Permissions::from_mode(0o700)).unwrap();
        }
        Registry::initialize(&data, &witness).unwrap();
        Registry::open(&data, &witness)
            .unwrap()
            .register(FIXTURE, 0, NOW)
            .unwrap();
        Self {
            root,
            data,
            witness,
            audit,
        }
    }
    fn open(&self) -> Registry {
        Registry::open(&self.data, &self.witness).unwrap()
    }
    fn backup(&self) -> (Vec<u8>, Vec<u8>) {
        (
            fs::read(self.data.join("registry.json")).unwrap(),
            fs::read(self.witness.join("head.json")).unwrap(),
        )
    }
    fn restore(&self, b: &(Vec<u8>, Vec<u8>)) {
        fs::write(self.data.join("registry.json"), &b.0).unwrap();
        fs::write(self.witness.join("head.json"), &b.1).unwrap();
    }
}
impl Drop for D {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}
fn deny(d: &D, a: &MockAnchor, reason: &str) {
    let r = d.open();
    let v = a.run(
        &r,
        &produce(Scenario::Registered, 1),
        &d.audit,
        "r1",
        NOW,
        7000,
        TARGET,
    );
    assert_eq!(v["reason"], reason);
    assert_eq!(v["consumer_invoked"], false);
    assert_eq!(v["audit_record"]["reason"], reason);
    assert_eq!(v["production_use_allowed"], false);
    assert!(!d.audit.join("data/observation.json").exists());
}
fn forge_head(d: &D) {
    use sha2::{Digest, Sha256};
    // Registry originally emits this typed canonical field order; replacements preserve it.
    let b = fs::read(d.data.join("registry.json")).unwrap();
    assert!(b.starts_with(b"{\"version\""));
    let v: serde_json::Value = serde_json::from_slice(&b).unwrap();
    let digest = format!("{:x}", Sha256::digest(&b));
    fs::write(d.witness.join("head.json"),serde_json::to_vec(&serde_json::json!({"generation":v["events"].as_array().unwrap().len(),"sha256":digest})).unwrap()).unwrap();
}
// Modify bytes without changing the typed Snapshot's canonical field ordering.
fn replace(d: &D, from: &str, to: &str) {
    let p = d.data.join("registry.json");
    let s = fs::read_to_string(&p).unwrap();
    assert!(s.contains(from));
    fs::write(p, s.replacen(from, to, 1)).unwrap();
}
#[test]
fn normal_guarded_pipeline() {
    let d = D::new();
    let r = d.open();
    let a = MockAnchor::capture_for_test(&r).unwrap();
    let v = a.run(
        &r,
        &produce(Scenario::Registered, 1),
        &d.audit,
        "r1",
        NOW,
        7000,
        TARGET,
    );
    assert_eq!(v["status"], "complete");
    assert_eq!(v["independent_production_anchor_verified"], false);
}
#[test]
fn normal_update_requires_explicit_acknowledgement() {
    let d = D::new();
    let r = d.open();
    let mut a = MockAnchor::capture_for_test(&r).unwrap();
    r.update(2, 1, NOW).unwrap();
    assert_eq!(a.check(&r), Err("anchor_not_current"));
    a.advance_for_test(&r).unwrap();
    assert!(a.check(&r).is_ok());
}
#[test]
fn missing_anchor_denies_and_audits() {
    let d = D::new();
    deny(&d, &MockAnchor::default(), "anchor_unavailable");
}
#[test]
fn registry_only_rollback() {
    let d = D::new();
    let b = d.backup();
    d.open().update(2, 1, NOW).unwrap();
    fs::write(d.data.join("registry.json"), b.0).unwrap();
    assert!(Registry::open(&d.data, &d.witness).is_err());
}
#[test]
fn witness_only_rollback() {
    let d = D::new();
    let b = d.backup();
    d.open().update(2, 1, NOW).unwrap();
    fs::write(d.witness.join("head.json"), b.1).unwrap();
    assert!(Registry::open(&d.data, &d.witness).is_err());
}
#[test]
fn simultaneous_rollback_detected_with_retained_anchor() {
    let d = D::new();
    let b = d.backup();
    d.open().update(2, 1, NOW).unwrap();
    let a = MockAnchor::capture_for_test(&d.open()).unwrap();
    d.restore(&b);
    deny(&d, &a, "anchor_stale_state");
}
#[test]
fn revoked_source_resurrection_detected() {
    let d = D::new();
    let b = d.backup();
    d.open().revoke(2, 1, NOW).unwrap();
    let a = MockAnchor::capture_for_test(&d.open()).unwrap();
    d.restore(&b);
    deny(&d, &a, "anchor_stale_state");
}
#[test]
fn advance_cannot_accept_old_backup() {
    let d = D::new();
    let b = d.backup();
    d.open().update(2, 1, NOW).unwrap();
    let mut a = MockAnchor::capture_for_test(&d.open()).unwrap();
    d.restore(&b);
    assert_eq!(a.advance_for_test(&d.open()), Err("anchor_stale_state"));
}
#[test]
fn forged_revision_with_rehashed_witness_detected() {
    let d = D::new();
    d.open().update(2, 1, NOW).unwrap();
    let a = MockAnchor::capture_for_test(&d.open()).unwrap();
    replace(&d, "\"revision\":2", "\"revision\":99");
    forge_head(&d);
    deny(&d, &a, "anchor_history_mismatch");
}
#[test]
fn revocation_removed_at_same_height_detected() {
    let d = D::new();
    d.open().revoke(2, 1, NOW).unwrap();
    let a = MockAnchor::capture_for_test(&d.open()).unwrap();
    replace(&d, "\"action\":\"revoke\"", "\"action\":\"update\"");
    forge_head(&d);
    deny(&d, &a, "anchor_history_mismatch");
}
#[test]
fn invalid_revision_without_rehash_rejected_locally() {
    let d = D::new();
    replace(&d, "\"revision\":1", "\"revision\":0");
    assert!(Registry::open(&d.data, &d.witness).is_err());
}
#[test]
fn registry_file_swapped_after_open() {
    let d = D::new();
    let r = d.open();
    let a = MockAnchor::capture_for_test(&r).unwrap();
    fs::write(d.data.join("registry.json"), b"{}").unwrap();
    let v = a.run(
        &r,
        &produce(Scenario::Registered, 1),
        &d.audit,
        "r1",
        NOW,
        7000,
        TARGET,
    );
    assert_eq!(v["reason"], "anchor_registry_invalid");
    assert_eq!(v["consumer_invoked"], false);
    assert_eq!(v["audit_record"]["reason"], v["reason"]);
}
#[test]
fn identical_file_replacement_is_semantically_indistinguishable() {
    let d = D::new();
    let a = MockAnchor::capture_for_test(&d.open()).unwrap();
    let b = d.backup();
    let p = d.data.join("replacement");
    fs::write(&p, &b.0).unwrap();
    fs::set_permissions(&p, fs::Permissions::from_mode(0o600)).unwrap();
    fs::rename(p, d.data.join("registry.json")).unwrap();
    assert!(a.check(&d.open()).is_ok());
}
#[test]
fn audit_history_rollback_detected() {
    let d = D::new();
    let b = d.backup();
    d.open().update(2, 1, NOW).unwrap();
    d.open().update(3, 2, NOW).unwrap();
    let a = MockAnchor::capture_for_test(&d.open()).unwrap();
    d.restore(&b);
    deny(&d, &a, "anchor_stale_state");
}
#[test]
fn audit_time_rewrite_with_rehash_detected() {
    let d = D::new();
    let a = MockAnchor::capture_for_test(&d.open()).unwrap();
    replace(&d, NOW, "1970-01-01T00:00:10.000Z");
    forge_head(&d);
    deny(&d, &a, "anchor_history_mismatch");
}
#[test]
fn audit_deleted_rejected_locally() {
    let d = D::new();
    fs::remove_file(d.data.join("registry.json")).unwrap();
    assert!(Registry::open(&d.data, &d.witness).is_err());
}
#[test]
fn anchor_and_storage_rollback_together_remain_undetectable() {
    let d = D::new();
    let b = d.backup();
    let old = MockAnchor::capture_for_test(&d.open()).unwrap();
    d.open().revoke(2, 1, NOW).unwrap();
    d.restore(&b);
    assert!(old.check(&d.open()).is_ok()); /* Mock does not prevent whole-world rollback. */
}
#[test]
fn reenrollment_after_anchor_loss_is_not_safe_recovery() {
    let d = D::new();
    let b = d.backup();
    d.open().revoke(2, 1, NOW).unwrap();
    d.restore(&b);
    let fresh = MockAnchor::capture_for_test(&d.open()).unwrap();
    assert!(fresh.check(&d.open()).is_ok()); /* Explicit limitation; no authenticated bootstrap. */
}
#[test]
fn same_revision_different_history_extension_denied() {
    let d = D::new();
    let mut a = MockAnchor::capture_for_test(&d.open()).unwrap();
    replace(&d, NOW, "1970-01-01T00:00:10.000Z");
    forge_head(&d);
    d.open().update(2, 1, "1970-01-01T00:00:10.000Z").unwrap();
    assert_eq!(
        a.advance_for_test(&d.open()),
        Err("anchor_history_mismatch")
    );
}
#[test]
fn rejected_anchor_audit_failure_never_consumer() {
    let d = D::new();
    fs::write(d.audit.join("audit.json"), b"broken").unwrap();
    fs::set_permissions(
        d.audit.join("audit.json"),
        fs::Permissions::from_mode(0o600),
    )
    .unwrap();
    let v = MockAnchor::default().run(
        &d.open(),
        &produce(Scenario::Registered, 1),
        &d.audit,
        "r1",
        NOW,
        7000,
        TARGET,
    );
    assert_ne!(v["status"], "complete");
    assert_eq!(v["consumer_invoked"], false);
    assert_eq!(v["mock_anchor_reason"], "anchor_unavailable");
}
#[test]
fn concurrent_writer_blocked_while_guard_runs() {
    let d = D::new();
    let r = d.open();
    let a = MockAnchor::capture_for_test(&r).unwrap();
    assert!(Registry::open(&d.data, &d.witness).is_err());
    assert!(a.check(&r).is_ok());
}
#[test]
fn incomplete_update_blocks_guard_and_recovery_requires_ack() {
    let d = D::new();
    let r = d.open();
    let mut a = MockAnchor::capture_for_test(&r).unwrap();
    assert!(
        r.change_with_hook("update", 2, 1, NOW, &|p| if p == "registry.json:partial" {
            Err("stop")
        } else {
            Ok(())
        })
        .is_err()
    );
    assert_eq!(a.check(&r), Err("anchor_registry_invalid"));
    drop(r);
    Registry::recover(&d.data, &d.witness, NOW).unwrap();
    let r = d.open();
    assert_eq!(a.check(&r), Err("anchor_not_current"));
    a.advance_for_test(&r).unwrap();
    assert!(a.check(&r).is_ok());
}
#[test]
fn matching_anchor_still_enforces_revocation() {
    let d = D::new();
    d.open().revoke(2, 1, NOW).unwrap();
    let r = d.open();
    let a = MockAnchor::capture_for_test(&r).unwrap();
    let v = a.run(
        &r,
        &produce(Scenario::Registered, 2),
        &d.audit,
        "r1",
        NOW,
        7000,
        TARGET,
    );
    assert_eq!(v["reason"], "mock_source_revoked");
    assert_eq!(v["consumer_invoked"], false);
}

#[test]
fn legacy_unguarded_path_can_bypass_retained_anchor() {
    let d = D::new();
    let b = d.backup();
    d.open().revoke(2, 1, NOW).unwrap();
    let a = MockAnchor::capture_for_test(&d.open()).unwrap();
    d.restore(&b);
    assert_eq!(a.check(&d.open()), Err("anchor_stale_state"));
    let v = d.open().run(
        &produce(Scenario::Registered, 1),
        &d.audit,
        "legacy",
        NOW,
        7000,
        TARGET,
    );
    assert_eq!(v["status"], "complete");
    assert_eq!(v["production_use_allowed"], false);
}
#[test]
fn acknowledging_forged_extension_is_not_authentication() {
    let d = D::new();
    let mut a = MockAnchor::capture_for_test(&d.open()).unwrap();
    d.open().update(2, 1, NOW).unwrap();
    replace(&d, "\"revision\":2", "\"revision\":99");
    forge_head(&d);
    assert_eq!(a.check(&d.open()), Err("anchor_not_current"));
    // Explicit test acknowledgement trusts the test controller, not an authenticated authority.
    a.advance_for_test(&d.open()).unwrap();
    assert!(a.check(&d.open()).is_ok());
}
#[test]
#[ignore]
fn guarded_crash_child() {
    let Some(data) = std::env::var_os("RIALO_GUARD_TEST_DATA") else {
        return;
    };
    let witness = std::env::var_os("RIALO_GUARD_TEST_WITNESS").unwrap();
    let marker = std::env::var_os("RIALO_GUARD_TEST_MARKER").unwrap();
    let r = Registry::open(std::path::Path::new(&data), std::path::Path::new(&witness)).unwrap();
    r.change_with_hook("update", 2, 1, NOW, &|p| {
        if p == "registry.json:partial" {
            fs::write(&marker, b"ready").unwrap();
            loop {
                std::thread::park();
            }
        }
        Ok(())
    })
    .unwrap();
}
#[test]
fn child_crash_retains_parent_anchor_and_requires_recovery_ack() {
    use std::{
        process::{Command, Stdio},
        time::{Duration, Instant},
    };
    let d = D::new();
    let mut a = MockAnchor::capture_for_test(&d.open()).unwrap();
    let marker = d.root.join("marker");
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(["--ignored", "--exact", "guarded_crash_child"])
        .env("RIALO_GUARD_TEST_DATA", &d.data)
        .env("RIALO_GUARD_TEST_WITNESS", &d.witness)
        .env("RIALO_GUARD_TEST_MARKER", &marker)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let start = Instant::now();
    while fs::read(&marker).ok().as_deref() != Some(b"ready") {
        if start.elapsed() > Duration::from_secs(12) {
            let _ = child.kill();
            let _ = child.wait();
            panic!("child checkpoint missing");
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    child.kill().unwrap();
    child.wait().unwrap();
    assert!(Registry::open(&d.data, &d.witness).is_err());
    Registry::recover(&d.data, &d.witness, NOW).unwrap();
    assert_eq!(a.check(&d.open()), Err("anchor_not_current"));
    a.advance_for_test(&d.open()).unwrap();
    assert!(a.check(&d.open()).is_ok());
}

#[test]
fn guard_receives_same_loaded_snapshot_and_blocks_consumer() {
    let d = D::new();
    let r = d.open();
    let v = r.run_with_guard(
        &produce(Scenario::Registered, 1),
        &d.audit,
        "r1",
        NOW,
        7000,
        TARGET,
        &|events| {
            assert_eq!(events.len(), 1);
            assert_eq!(events[0].revision, 1);
            Err("anchor_history_mismatch")
        },
    );
    assert_eq!(v["consumer_invoked"], false);
    assert_eq!(v["reason"], "anchor_history_mismatch");
    assert!(!d.audit.join("data/observation.json").exists());
}
