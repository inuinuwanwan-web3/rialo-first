#[path = "../examples/support/safe_observation_save.rs"]
mod store;
use serde_json::{Value, json};
use std::{
    fs,
    os::unix::fs::{PermissionsExt, symlink},
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};
const ONE: &[u8] = include_bytes!("fixtures/observation_metadata/synthetic-1.json");
const TWO: &[u8] = include_bytes!("fixtures/observation_metadata/synthetic-2.json");
const NOW: &str = "1970-01-01T00:00:09.000Z";
const TARGET: &str = "11111111111111111111111111111111";
static NEXT: AtomicU64 = AtomicU64::new(0);
struct Dir(PathBuf);
impl Dir {
    fn new() -> Self {
        let p = std::env::temp_dir().join(format!(
            "rialo-save-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        ));
        fs::create_dir(&p).unwrap();
        fs::set_permissions(&p, fs::Permissions::from_mode(0o700)).unwrap();
        Self(p)
    }
    fn dest(&self) -> PathBuf {
        self.0.join("observation.json")
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn save(d: &Dir, b: &[u8], policy: &str) -> Value {
    store::save(b, &d.dest(), NOW, 7000, TARGET, policy)
}
fn changed(f: impl FnOnce(&mut Value)) -> Vec<u8> {
    let mut v: Value = serde_json::from_slice(ONE).unwrap();
    f(&mut v);
    serde_json::to_vec(&v).unwrap()
}
fn deny(v: &Value) {
    assert_eq!(v["status"], "rejected");
    assert_eq!(v["consumer_invoked"], false);
    assert!(v["analysis"].is_null());
}
#[test]
fn normal_atomic_save_and_analysis() {
    let d = Dir::new();
    let v = save(&d, ONE, "synthetic-v1");
    assert_eq!(v["status"], "analyzed");
    assert_eq!(v["analysis"]["not_found"], 1);
    assert_eq!(fs::read(d.dest()).unwrap(), ONE);
    assert_eq!(v["source_authentication"], "UNVERIFIED");
    assert_eq!(v["production_use_allowed"], false);
    assert!(!d.0.join(".observation.pending").exists());
}
#[test]
fn update_second_registered_fixture() {
    let d = Dir::new();
    save(&d, ONE, "synthetic-v1");
    let v = save(&d, TWO, "synthetic-v2");
    assert_eq!(v["status"], "analyzed");
    assert_eq!(v["analysis"]["success"], 1);
    assert_eq!(fs::read(d.dest()).unwrap(), TWO);
}
#[test]
fn same_data_skips_consumer() {
    let d = Dir::new();
    save(&d, ONE, "synthetic-v1");
    let v = save(&d, ONE, "synthetic-v1");
    assert_eq!(v["status"], "duplicate_skipped");
    assert_eq!(v["consumer_invoked"], false);
    assert_eq!(fs::read(d.dest()).unwrap(), ONE);
}
#[test]
fn rollback_rejected() {
    let d = Dir::new();
    save(&d, TWO, "synthetic-v2");
    let v = save(&d, ONE, "synthetic-v1");
    deny(&v);
    assert_eq!(v["reason"], "older_observation_rejected");
    assert_eq!(fs::read(d.dest()).unwrap(), TWO);
}
#[test]
fn malformed_json_preserves_existing() {
    let d = Dir::new();
    save(&d, ONE, "synthetic-v1");
    deny(&save(&d, b"{", "synthetic-v1"));
    assert_eq!(fs::read(d.dest()).unwrap(), ONE);
}
#[test]
fn missing_required_field_rejected() {
    let d = Dir::new();
    let b = changed(|v| {
        v.as_object_mut().unwrap().remove("timestamp_utc");
    });
    deny(&save(&d, &b, "synthetic-v1"));
    assert!(!d.dest().exists());
}
#[test]
fn oversize_rejected_before_store() {
    let d = Dir::new();
    deny(&save(&d, &vec![b' '; 1048577], "synthetic-v1"));
    assert_eq!(fs::read_dir(&d.0).unwrap().count(), 0);
}
#[test]
fn invalid_destination_rejected() {
    let d = Dir::new();
    let v = store::save(
        ONE,
        &d.0.join("other.json"),
        NOW,
        7000,
        TARGET,
        "synthetic-v1",
    );
    deny(&v);
    assert_eq!(fs::read_dir(&d.0).unwrap().count(), 0);
}
#[test]
fn relative_and_traversal_rejected() {
    let d = Dir::new();
    for p in [
        PathBuf::from("relative/observation.json"),
        d.0.join("../observation.json"),
    ] {
        deny(&store::save(ONE, &p, NOW, 7000, TARGET, "synthetic-v1"));
    }
}
#[test]
fn symlink_parent_rejected() {
    let d = Dir::new();
    let link = d.0.join("alias");
    symlink(&d.0, &link).unwrap();
    deny(&store::save(
        ONE,
        &link.join("observation.json"),
        NOW,
        7000,
        TARGET,
        "synthetic-v1",
    ));
    assert!(!d.dest().exists());
}
#[test]
fn symlink_target_rejected() {
    let d = Dir::new();
    let external = Dir::new();
    fs::write(external.dest(), b"untouched").unwrap();
    symlink(external.dest(), d.dest()).unwrap();
    deny(&save(&d, ONE, "synthetic-v1"));
    assert_eq!(fs::read(external.dest()).unwrap(), b"untouched");
}
#[test]
fn pending_symlink_preserved_not_followed() {
    let d = Dir::new();
    let external = Dir::new();
    fs::write(external.dest(), b"untouched").unwrap();
    symlink(external.dest(), d.0.join(".observation.pending")).unwrap();
    deny(&save(&d, ONE, "synthetic-v1"));
    assert_eq!(fs::read(external.dest()).unwrap(), b"untouched");
}
#[test]
fn nonprivate_directory_rejected() {
    let d = Dir::new();
    fs::set_permissions(&d.0, fs::Permissions::from_mode(0o755)).unwrap();
    deny(&save(&d, ONE, "synthetic-v1"));
    assert!(!d.dest().exists());
}
#[test]
fn partial_write_preserves_old() {
    let d = Dir::new();
    save(&d, ONE, "synthetic-v1");
    let v = store::save_with_fault(
        TWO,
        &d.dest(),
        NOW,
        7000,
        TARGET,
        "synthetic-v2",
        store::Fault::PartialWrite,
    );
    deny(&v);
    assert_eq!(fs::read(d.dest()).unwrap(), ONE);
    assert!(!d.0.join(".observation.pending").exists());
}
#[test]
fn corrupt_stage_preserves_old() {
    let d = Dir::new();
    save(&d, ONE, "synthetic-v1");
    let v = store::save_with_fault(
        TWO,
        &d.dest(),
        NOW,
        7000,
        TARGET,
        "synthetic-v2",
        store::Fault::CorruptStage,
    );
    deny(&v);
    assert_eq!(fs::read(d.dest()).unwrap(), ONE);
}
#[test]
fn before_rename_preserves_old() {
    let d = Dir::new();
    save(&d, ONE, "synthetic-v1");
    deny(&store::save_with_fault(
        TWO,
        &d.dest(),
        NOW,
        7000,
        TARGET,
        "synthetic-v2",
        store::Fault::BeforeRename,
    ));
    assert_eq!(fs::read(d.dest()).unwrap(), ONE);
}
#[test]
fn after_rename_uncertainty_skips_analysis_keeps_valid_new() {
    let d = Dir::new();
    save(&d, ONE, "synthetic-v1");
    let v = store::save_with_fault(
        TWO,
        &d.dest(),
        NOW,
        7000,
        TARGET,
        "synthetic-v2",
        store::Fault::AfterRename,
    );
    deny(&v);
    assert_eq!(v["reason"], "commit_durability_unknown");
    assert_eq!(fs::read(d.dest()).unwrap(), TWO);
    assert_eq!(save(&d, TWO, "synthetic-v2")["status"], "duplicate_skipped");
}
#[test]
fn stale_and_future_refused_without_writes() {
    let d = Dir::new();
    for now in ["1970-01-01T00:00:09.001Z", "1970-01-01T00:00:08.999Z"] {
        deny(&store::save(
            ONE,
            &d.dest(),
            now,
            7000,
            TARGET,
            "synthetic-v1",
        ));
    }
    assert_eq!(fs::read_dir(&d.0).unwrap().count(), 0);
}
#[test]
fn unknown_source_rejected() {
    let d = Dir::new();
    let b = changed(|v| v["source"]["endpoint"] = json!("https://untrusted.invalid/"));
    deny(&save(&d, &b, "synthetic-v1"));
}
#[test]
fn wrong_target_rejected() {
    let d = Dir::new();
    deny(&store::save(
        ONE,
        &d.dest(),
        NOW,
        7000,
        "FAyTs54yLpZ4KRHot8dVpJaoJJAibwkfEi9ck3NjHVc6",
        "synthetic-v1",
    ));
}
#[test]
fn wrong_network_rejected() {
    let d = Dir::new();
    let b = changed(|v| v["network"] = json!("testnet"));
    deny(&save(&d, &b, "synthetic-v1"));
}
#[test]
fn checksum_mismatch_rejected() {
    let d = Dir::new();
    let b = changed(|v| v["context"]["slot"] = json!(999));
    let v = save(&d, &b, "synthetic-v1");
    deny(&v);
    assert_eq!(v["reason"], "integrity_mismatch");
}
#[test]
fn payload_or_secret_field_not_saved_or_logged() {
    let d = Dir::new();
    let b = changed(|v| v["extra"] = json!("PRIVATE_TEST_SENTINEL"));
    let v = save(&d, &b, "synthetic-v1");
    deny(&v);
    assert!(!v.to_string().contains("PRIVATE_TEST_SENTINEL"));
    assert!(!d.dest().exists());
}
#[test]
fn busy_lock_rejects_without_overwrite() {
    use std::fs::OpenOptions;
    use std::os::unix::fs::OpenOptionsExt;
    let d = Dir::new();
    save(&d, ONE, "synthetic-v1");
    let f = OpenOptions::new()
        .read(true)
        .write(true)
        .mode(0o600)
        .open(d.0.join(".observation.lock"))
        .unwrap();
    f.try_lock().unwrap();
    let v = save(&d, TWO, "synthetic-v2");
    deny(&v);
    assert_eq!(v["reason"], "store_busy");
    assert_eq!(fs::read(d.dest()).unwrap(), ONE);
}
#[test]
fn unrecognized_existing_data_is_not_overwritten() {
    let d = Dir::new();
    fs::write(d.dest(), b"existing-normal-data").unwrap();
    fs::set_permissions(d.dest(), fs::Permissions::from_mode(0o600)).unwrap();
    deny(&save(&d, ONE, "synthetic-v1"));
    assert_eq!(fs::read(d.dest()).unwrap(), b"existing-normal-data");
}
#[test]
fn unknown_policy_rejected() {
    let d = Dir::new();
    deny(&save(&d, ONE, "production"));
    assert_eq!(fs::read_dir(&d.0).unwrap().count(), 0);
}

#[test]
fn consumer_failure_preserves_committed_report_and_does_not_retry() {
    let d = Dir::new();
    let v = store::save_with_fault(
        ONE,
        &d.dest(),
        NOW,
        7000,
        TARGET,
        "synthetic-v1",
        store::Fault::ConsumerFailure,
    );
    assert_eq!(v["status"], "rejected");
    assert_eq!(v["reason"], "consumer_failed");
    assert_eq!(v["consumer_invoked"], true);
    assert_eq!(v["save_status"], "atomically_committed");
    assert_eq!(fs::read(d.dest()).unwrap(), ONE);
    let retry = save(&d, ONE, "synthetic-v1");
    assert_eq!(retry["status"], "duplicate_skipped");
    assert_eq!(retry["consumer_invoked"], false);
}
