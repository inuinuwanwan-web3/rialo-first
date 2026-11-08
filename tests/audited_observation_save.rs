#[path = "../examples/support/audited_observation_save.rs"]
mod audit;
use serde_json::{Value, json};
use std::{
    fs,
    os::unix::fs::{PermissionsExt, symlink},
    path::PathBuf,
    process::{Command, Stdio},
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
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
            "rialo-audited-test-{}-{}",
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
fn run(d: &Dir, id: &str, b: &[u8], policy: &str) -> Value {
    audit::run(b, &d.store(), id, NOW, 7000, TARGET, policy)
}
fn inspect(d: &Dir) -> Value {
    audit::inspect(&d.store(), NOW, 7000)
}
#[test]
fn normal_run_audits_all_stages() {
    let d = Dir::new();
    let v = run(&d, "r1", ONE, "synthetic-v1");
    assert_eq!(v["status"], "complete");
    assert_eq!(v["audit_record"]["consumer"], "succeeded");
    assert_eq!(v["audit_record"]["save"], "committed");
    assert_eq!(v["source_authentication"], "UNVERIFIED");
    assert_eq!(v["production_use_allowed"], false);
    assert_eq!(
        fs::read(d.store().join("data/observation.json")).unwrap(),
        ONE
    );
}
#[test]
fn same_run_id_never_reused() {
    let d = Dir::new();
    run(&d, "r1", ONE, "synthetic-v1");
    let v = run(&d, "r1", TWO, "synthetic-v2");
    assert_eq!(v["status"], "duplicate_id");
    assert_eq!(inspect(&d)["records"].as_array().unwrap().len(), 2);
    assert_eq!(v["audit_record"]["requested_run_id"], "r1");
}
#[test]
fn same_input_new_id_skips_consumer() {
    let d = Dir::new();
    run(&d, "r1", ONE, "synthetic-v1");
    let v = run(&d, "r2", ONE, "synthetic-v1");
    assert_eq!(v["reason"], "input_already_attempted");
    assert_eq!(v["consumer_invoked"], false);
}
#[test]
fn previously_stored_bytes_do_not_replay() {
    let d = Dir::new();
    run(&d, "r1", ONE, "synthetic-v1");
    let b = fs::read(d.store().join("data/observation.json")).unwrap();
    assert_eq!(
        run(&d, "r2", &b, "synthetic-v1")["reason"],
        "input_already_attempted"
    );
}
#[test]
fn rejected_source_is_audited_without_secret_echo() {
    let d = Dir::new();
    let mut v: Value = serde_json::from_slice(ONE).unwrap();
    v["extra"] = json!("PRIVATE_TEST_SENTINEL");
    let out = run(&d, "r1", &serde_json::to_vec(&v).unwrap(), "synthetic-v1");
    assert_eq!(out["status"], "rejected");
    let raw = fs::read_to_string(d.store().join("audit.json")).unwrap();
    assert!(!raw.contains("PRIVATE_TEST_SENTINEL"));
    assert_eq!(inspect(&d)["records"][0]["validation"], "rejected");
}
#[test]
fn audit_failure_before_consumer_is_not_success() {
    let d = Dir::new();
    let v = audit::run_with_hook(
        ONE,
        &d.store(),
        "r1",
        NOW,
        7000,
        TARGET,
        "synthetic-v1",
        &|point| {
            if point == "audit_partial:intent" {
                Err("injected_audit_write_failure")
            } else {
                Ok(())
            }
        },
    );
    assert_eq!(v["status"], "rejected");
    assert_eq!(v["consumer_invoked"], false);
    assert_eq!(inspect(&d)["status"], "recovery_required");
    assert!(!d.store().join("data/observation.json").exists());
}
#[test]
fn audit_failure_after_consumer_is_not_success() {
    let d = Dir::new();
    let v = audit::run_with_hook(
        ONE,
        &d.store(),
        "r1",
        NOW,
        7000,
        TARGET,
        "synthetic-v1",
        &|point| {
            if point == "audit_partial:complete" {
                Err("injected_final_audit_failure")
            } else {
                Ok(())
            }
        },
    );
    assert_eq!(v["status"], "rejected");
    assert_eq!(v["consumer_invoked"], true);
    assert_eq!(inspect(&d)["records"][0]["consumer_outcome"], "UNKNOWN");
}
#[test]
fn checksum_tampering_is_detected() {
    let d = Dir::new();
    run(&d, "r1", ONE, "synthetic-v1");
    let p = d.store().join("audit.json");
    let mut v: Value = serde_json::from_slice(&fs::read(&p).unwrap()).unwrap();
    v["payload"]["records"][0]["phase"] = json!("rejected");
    fs::write(&p, serde_json::to_vec(&v).unwrap()).unwrap();
    assert_eq!(inspect(&d)["reason"], "audit_checksum_mismatch");
    assert_eq!(run(&d, "r2", TWO, "synthetic-v2")["status"], "rejected");
}
#[test]
fn concurrent_duplicate_attempts_do_not_both_analyze() {
    let d = Dir::new();
    let p = d.store();
    let mut handles = vec![];
    for i in 0..4 {
        let p = p.clone();
        handles.push(std::thread::spawn(move || {
            audit::run(ONE, &p, &format!("r{i}"), NOW, 7000, TARGET, "synthetic-v1")
        }));
    }
    let results: Vec<_> = handles.into_iter().map(|h| h.join().unwrap()).collect();
    assert_eq!(
        results.iter().filter(|v| v["status"] == "complete").count(),
        1
    );
    assert!(
        results
            .iter()
            .filter(|v| v["status"] != "complete")
            .all(|v| v["consumer_invoked"] == false)
    );
}
#[test]
fn fresh_health_then_update_overdue_without_reset_by_duplicate() {
    let d = Dir::new();
    run(&d, "r1", ONE, "synthetic-v1");
    assert_eq!(inspect(&d)["health"]["freshness"], "fresh");
    run(&d, "r2", ONE, "synthetic-v1");
    let out = audit::inspect(&d.store(), "1970-01-01T00:00:09.001Z", 7000);
    assert_eq!(out["health"]["freshness"], "stale");
    assert_eq!(out["health"]["update_status"], "overdue");
}
#[test]
fn future_and_clock_regression_fail_closed() {
    let d = Dir::new();
    run(&d, "r1", ONE, "synthetic-v1");
    let v = audit::run(
        TWO,
        &d.store(),
        "r2",
        "1970-01-01T00:00:08.999Z",
        7000,
        TARGET,
        "synthetic-v2",
    );
    assert_eq!(v["reason"], "clock_regression");
    assert_eq!(
        audit::inspect(&d.store(), "1970-01-01T00:00:08.999Z", 7000)["health"]["freshness"],
        "unknown"
    );
}
#[test]
fn missing_time_is_rejected_and_audited() {
    let d = Dir::new();
    let mut v: Value = serde_json::from_slice(ONE).unwrap();
    v.as_object_mut()
        .unwrap()
        .remove("observation_completed_at_utc");
    let v = run(&d, "r1", &serde_json::to_vec(&v).unwrap(), "synthetic-v1");
    assert_eq!(v["status"], "rejected");
    assert_eq!(inspect(&d)["records"][0]["phase"], "rejected");
}
#[test]
fn saved_wall_time_does_not_refresh_acquisition_age() {
    let d = Dir::new();
    let v = run(&d, "r1", ONE, "synthetic-v1");
    assert_ne!(v["audit_record"]["run_time_utc"], NOW);
    assert!(v["audit_record"]["saved_at_utc"].is_string());
    assert_ne!(
        v["audit_record"]["saved_at_utc"],
        v["audit_record"]["acquisition_completed_at_utc"]
    );
    let out = inspect(&d);
    assert_eq!(
        out["health"]["evidence"]["freshness_evidence"]["age_ms"],
        7000
    );
}
#[test]
fn invalid_health_clock_and_limit_denied() {
    let d = Dir::new();
    assert_eq!(
        audit::inspect(&d.store(), "bad", 1)["reason"],
        "invalid_health_policy"
    );
    assert_eq!(
        audit::inspect(&d.store(), NOW, 0)["reason"],
        "invalid_health_policy"
    );
}
#[test]
fn unrecognized_data_health_is_unknown() {
    let d = Dir::new();
    run(&d, "r1", ONE, "synthetic-v1");
    fs::write(d.store().join("data/observation.json"), b"{}").unwrap();
    assert_eq!(inspect(&d)["health"]["freshness"], "unknown");
}
#[test]
fn audit_symlink_cannot_overwrite_target() {
    let d = Dir::new();
    let other = d.0.join("outside.json");
    fs::write(&other, b"unchanged").unwrap();
    symlink(&other, d.store().join("audit.json")).unwrap();
    assert_eq!(run(&d, "r1", ONE, "synthetic-v1")["status"], "rejected");
    assert_eq!(fs::read(other).unwrap(), b"unchanged");
}
#[test]
fn newer_update_is_audited_then_older_input_not_replayed() {
    let d = Dir::new();
    run(&d, "r1", ONE, "synthetic-v1");
    assert_eq!(run(&d, "r2", TWO, "synthetic-v2")["status"], "complete");
    assert_eq!(
        run(&d, "r3", ONE, "synthetic-v1")["reason"],
        "input_already_attempted"
    );
    assert_eq!(
        fs::read(d.store().join("data/observation.json")).unwrap(),
        TWO
    );
}

#[test]
#[ignore]
fn crash_child_entry() {
    let Some(root) = std::env::var_os("RIALO_AUDIT_TEST_ROOT") else {
        return;
    };
    let stop = std::env::var("RIALO_AUDIT_TEST_POINT").unwrap();
    let marker = PathBuf::from(std::env::var_os("RIALO_AUDIT_TEST_MARKER").unwrap());
    let _ = audit::run_with_hook(
        TWO,
        &PathBuf::from(root),
        "crash_run",
        NOW,
        7000,
        TARGET,
        "synthetic-v2",
        &|point| {
            if point == stop {
                fs::write(&marker, point).unwrap();
                loop {
                    std::thread::park();
                }
            }
            Ok(())
        },
    );
}
fn crash(point: &str, complete: bool) {
    let d = Dir::new();
    assert_eq!(run(&d, "base", ONE, "synthetic-v1")["status"], "complete");
    let marker = d.0.join("checkpoint");
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(["--ignored", "--exact", "crash_child_entry", "--nocapture"])
        .env("RIALO_AUDIT_TEST_ROOT", d.store())
        .env("RIALO_AUDIT_TEST_POINT", point)
        .env("RIALO_AUDIT_TEST_MARKER", &marker)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let start = Instant::now();
    while fs::read_to_string(&marker).ok().as_deref() != Some(point) {
        if start.elapsed() > Duration::from_secs(10) {
            let _ = child.kill();
            let _ = child.wait();
            panic!("checkpoint unavailable {point}");
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    child.kill().unwrap();
    child.wait().unwrap();
    let stored = fs::read(d.store().join("data/observation.json")).unwrap();
    assert!(stored == ONE || stored == TWO);
    if [
        "data_stage_created",
        "data_partial_write",
        "data_before_fsync",
        "data_before_rename",
        "audit_partial:save_started",
    ]
    .contains(&point)
    {
        assert_eq!(stored, ONE);
    } else {
        assert_eq!(stored, TWO);
    }
    let health = inspect(&d);
    assert_eq!(
        health["status"],
        if complete {
            "inspected"
        } else {
            "recovery_required"
        }
    );
    if [
        "data_stage_created",
        "data_partial_write",
        "data_before_fsync",
        "data_before_rename",
    ]
    .contains(&point)
    {
        assert_eq!(
            health["records"].as_array().unwrap().last().unwrap()["save_observed"],
            "incomplete_staging"
        );
    }
    let v = run(&d, "retry", TWO, "synthetic-v2");
    assert_ne!(v["status"], "complete");
    assert_eq!(v["consumer_invoked"], false);
    if point == "before_consumer" || point == "after_consumer" || point == "audit_partial:complete"
    {
        let records = health["records"].as_array().unwrap();
        assert_eq!(records.last().unwrap()["consumer_outcome"], "UNKNOWN");
    }
}
#[test]
fn kill_after_stage_create() {
    crash("data_stage_created", false);
}
#[test]
fn kill_partial_write() {
    crash("data_partial_write", false);
}
#[test]
fn kill_before_fsync() {
    crash("data_before_fsync", false);
}
#[test]
fn kill_before_rename() {
    crash("data_before_rename", false);
}
#[test]
fn kill_after_rename() {
    crash("data_after_rename", false);
}
#[test]
fn kill_partial_audit_update() {
    crash("audit_partial:save_started", false);
}
#[test]
fn kill_before_consumer() {
    crash("before_consumer", false);
}
#[test]
fn kill_after_consumer() {
    crash("after_consumer", false);
}
#[test]
fn kill_final_audit_write() {
    crash("audit_partial:complete", false);
}
#[test]
fn kill_after_durable_complete() {
    crash("audit_committed:complete", true);
}

#[test]
fn capacity_is_bounded_without_eviction() {
    use sha2::{Digest, Sha256};
    let d = Dir::new();
    let _ = run(&d, "rejected", b"{", "synthetic-v1");
    let p = d.store().join("audit.json");
    let mut v: Value = serde_json::from_slice(&fs::read(&p).unwrap()).unwrap();
    let r = v["payload"]["records"][0].clone();
    let rows: Vec<Value> = (0..128)
        .map(|i| {
            let mut r = r.clone();
            r["seq"] = json!(i + 1);
            r["run_id"] = json!(format!("r{i}"));
            r
        })
        .collect();
    v["payload"]["records"] = json!(rows);
    v["sha256"] = json!(format!(
        "{:x}",
        Sha256::digest(serde_json::to_vec(&v["payload"]).unwrap())
    ));
    let before = serde_json::to_vec(&v).unwrap();
    fs::write(&p, &before).unwrap();
    assert_eq!(
        run(&d, "overflow", ONE, "synthetic-v1")["reason"],
        "audit_capacity_reached"
    );
    assert_eq!(fs::read(&p).unwrap(), before);
}
#[test]
fn audit_rollback_with_newer_data_is_detected() {
    let d = Dir::new();
    run(&d, "r1", ONE, "synthetic-v1");
    let p = d.store().join("audit.json");
    let old = fs::read(&p).unwrap();
    run(&d, "r2", TWO, "synthetic-v2");
    fs::write(&p, old).unwrap();
    assert_eq!(inspect(&d)["reason"], "audit_data_mismatch");
    assert_eq!(
        fs::read(d.store().join("data/observation.json")).unwrap(),
        TWO
    );
}
