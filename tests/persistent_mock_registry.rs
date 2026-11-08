#[path = "../examples/support/persistent_mock_registry.rs"]
mod registry;
use registry::{
    Registry,
    verifier::{
        FIXTURE,
        adapter::{Scenario, produce},
    },
};
use std::{
    fs,
    os::unix::fs::{PermissionsExt, symlink},
    path::PathBuf,
    process::{Command, Stdio},
    sync::{
        Arc, Barrier,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
const NOW: &str = "1970-01-01T00:00:09.000Z";
const TARGET: &str = "11111111111111111111111111111111";
static NEXT: AtomicU64 = AtomicU64::new(0);
struct D {
    root: PathBuf,
    data: PathBuf,
    witness: PathBuf,
    consumer: PathBuf,
}
impl D {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "rialo-persistent-registry-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        ));
        fs::create_dir(&root).unwrap();
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
        let data = root.join("data");
        let witness = root.join("witness");
        let consumer = root.join("consumer");
        for p in [&data, &witness, &consumer] {
            fs::create_dir(p).unwrap();
            fs::set_permissions(p, fs::Permissions::from_mode(0o700)).unwrap();
        }
        Self {
            root,
            data,
            witness,
            consumer,
        }
    }
    fn init() -> Self {
        let d = Self::new();
        Registry::initialize(&d.data, &d.witness).unwrap();
        d
    }
    fn open(&self) -> Registry {
        Registry::open(&self.data, &self.witness).unwrap()
    }
    fn registered() -> Self {
        let d = Self::init();
        d.open().register(FIXTURE, 0, NOW).unwrap();
        d
    }
    fn run(&self, rev: u64) -> serde_json::Value {
        self.open().run(
            &produce(Scenario::Registered, rev),
            &self.consumer,
            "r1",
            NOW,
            7000,
            TARGET,
        )
    }
}
impl Drop for D {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}
fn denied(v: &serde_json::Value) {
    assert_eq!(v["consumer_invoked"], false);
    assert_eq!(v["production_use_allowed"], false);
    assert_ne!(v["status"], "complete");
}
#[test]
fn register_reload_and_analyze() {
    let d = D::registered();
    assert_eq!(d.open().events().unwrap()[0].action, "register");
    let o = d.run(1);
    assert_eq!(o["status"], "complete");
    assert_eq!(o["production_use_allowed"], false);
    assert_eq!(o["result"]["account_existence_verified"], false);
}
#[test]
fn empty_registry_denies() {
    let d = D::init();
    denied(&d.run(1));
}
#[test]
fn update_reload() {
    let d = D::registered();
    d.open().update(2, 1, NOW).unwrap();
    assert_eq!(d.open().events().unwrap()[1].action, "update");
    assert_eq!(d.run(2)["status"], "complete");
}
#[test]
fn old_evidence_after_update() {
    let d = D::registered();
    d.open().update(2, 1, NOW).unwrap();
    denied(&d.run(1));
}
#[test]
fn revoke_reload_and_deny() {
    let d = D::registered();
    d.open().revoke(2, 1, NOW).unwrap();
    let o = d.run(2);
    denied(&o);
    assert_eq!(o["reason"], "mock_source_revoked");
}
#[test]
fn revoked_cannot_reregister() {
    let d = D::registered();
    d.open().revoke(2, 1, NOW).unwrap();
    assert!(d.open().register(FIXTURE, 2, NOW).is_err());
    denied(&d.run(2));
}
#[test]
fn revoked_cannot_update() {
    let d = D::registered();
    d.open().revoke(2, 1, NOW).unwrap();
    assert!(d.open().update(3, 2, NOW).is_err());
}
#[test]
fn duplicate_registration() {
    let d = D::registered();
    assert!(d.open().register(FIXTURE, 1, NOW).is_err());
    assert_eq!(d.open().generation().unwrap(), 1);
}
#[test]
fn invalid_registration() {
    let d = D::init();
    assert!(d.open().register(b"{}", 0, NOW).is_err());
    assert_eq!(d.open().generation().unwrap(), 0);
}
#[test]
fn expired_registration_denied() {
    let d = D::registered();
    denied(&d.open().run(
        &produce(Scenario::Registered, 1),
        &d.consumer,
        "r1",
        "1970-01-01T00:00:20.001Z",
        30000,
        TARGET,
    ));
}
#[test]
fn stale_denied() {
    let d = D::registered();
    denied(&d.open().run(
        &produce(Scenario::Registered, 1),
        &d.consumer,
        "r1",
        NOW,
        6999,
        TARGET,
    ));
}
#[test]
fn tampered_data_denied() {
    let d = D::registered();
    denied(&d.open().run(
        &produce(Scenario::Tampered, 1),
        &d.consumer,
        "r1",
        NOW,
        7000,
        TARGET,
    ));
}
#[test]
fn management_conflict() {
    let d = D::registered();
    assert_eq!(d.open().update(2, 0, NOW), Err("registry_update_conflict"));
}
#[test]
fn revision_rollback_denied() {
    let d = D::registered();
    assert!(d.open().update(1, 1, NOW).is_err());
}
#[test]
fn invalid_time_preserves_state() {
    let d = D::registered();
    assert!(d.open().update(2, 1, "invalid").is_err());
    assert_eq!(d.open().generation().unwrap(), 1);
}
#[test]
fn clock_rollback_denied() {
    let d = D::registered();
    assert!(d.open().update(2, 1, "1970-01-01T00:00:08.999Z").is_err());
}
#[test]
fn registry_corruption_blocks_reload() {
    let d = D::registered();
    fs::write(d.data.join("registry.json"), b"{").unwrap();
    assert!(Registry::open(&d.data, &d.witness).is_err());
}
#[test]
fn corruption_after_open_never_consumer() {
    let d = D::registered();
    let r = d.open();
    fs::write(d.data.join("registry.json"), b"{}").unwrap();
    denied(&r.run(
        &produce(Scenario::Registered, 1),
        &d.consumer,
        "r1",
        NOW,
        7000,
        TARGET,
    ));
}
#[test]
fn witness_corruption() {
    let d = D::registered();
    fs::write(d.witness.join("head.json"), b"{}").unwrap();
    assert!(Registry::open(&d.data, &d.witness).is_err());
}
#[test]
fn missing_state_not_bootstrapped() {
    let d = D::registered();
    fs::remove_file(d.data.join("registry.json")).unwrap();
    assert!(Registry::open(&d.data, &d.witness).is_err());
    assert!(Registry::initialize(&d.data, &d.witness).is_err());
}
#[test]
fn old_registry_rollback_detected() {
    let d = D::registered();
    let old = fs::read(d.data.join("registry.json")).unwrap();
    d.open().revoke(2, 1, NOW).unwrap();
    fs::write(d.data.join("registry.json"), old).unwrap();
    assert!(Registry::open(&d.data, &d.witness).is_err());
    assert!(Registry::recover(&d.data, &d.witness, NOW).is_err());
}
#[test]
fn old_witness_rollback_detected() {
    let d = D::registered();
    let old = fs::read(d.witness.join("head.json")).unwrap();
    d.open().update(2, 1, NOW).unwrap();
    fs::write(d.witness.join("head.json"), old).unwrap();
    assert!(Registry::open(&d.data, &d.witness).is_err());
}
#[test]
fn coordinated_rollback_is_outside_local_guarantee() {
    let d = D::registered();
    let old = fs::read(d.data.join("registry.json")).unwrap();
    let head = fs::read(d.witness.join("head.json")).unwrap();
    d.open().revoke(2, 1, NOW).unwrap();
    fs::write(d.data.join("registry.json"), old).unwrap();
    fs::write(d.witness.join("head.json"), head).unwrap();
    assert_eq!(d.open().generation().unwrap(), 1); /* Explicit limitation: external immutable anchor required. */
}
#[test]
fn symlink_data_rejected() {
    let d = D::registered();
    fs::remove_file(d.data.join("registry.json")).unwrap();
    symlink(d.witness.join("head.json"), d.data.join("registry.json")).unwrap();
    assert!(Registry::open(&d.data, &d.witness).is_err());
}
#[test]
fn symlink_directory_rejected() {
    let d = D::registered();
    let alias = d.root.join("alias");
    symlink(&d.data, &alias).unwrap();
    assert!(Registry::open(&alias, &d.witness).is_err());
}
#[test]
fn path_traversal_rejected() {
    let d = D::registered();
    assert!(Registry::open(&d.data.join("../data"), &d.witness).is_err());
}
#[test]
fn directory_permissions_rejected() {
    let d = D::registered();
    fs::set_permissions(&d.data, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(Registry::open(&d.data, &d.witness).is_err());
}
#[test]
fn file_permissions_rejected() {
    let d = D::registered();
    fs::set_permissions(
        d.data.join("registry.json"),
        fs::Permissions::from_mode(0o644),
    )
    .unwrap();
    assert!(Registry::open(&d.data, &d.witness).is_err());
}
#[test]
fn hardlink_rejected() {
    let d = D::registered();
    fs::hard_link(d.data.join("registry.json"), d.root.join("link")).unwrap();
    assert!(Registry::open(&d.data, &d.witness).is_err());
}
#[test]
fn separate_witness_required() {
    let d = D::registered();
    assert!(Registry::open(&d.data, &d.data).is_err());
}
#[test]
fn active_lock_refuses_parallel_open() {
    let d = D::registered();
    let _r = d.open();
    assert!(Registry::open(&d.data, &d.witness).is_err());
}
#[test]
fn parallel_updates_one_wins() {
    let d = D::registered();
    let b = Arc::new(Barrier::new(3));
    let mut children = vec![];
    for _ in 0..2 {
        let (a, w, b) = (d.data.clone(), d.witness.clone(), b.clone());
        children.push(std::thread::spawn(move || {
            b.wait();
            Registry::open(&a, &w)
                .and_then(|r| r.update(2, 1, NOW))
                .is_ok()
        }));
    }
    b.wait();
    let wins: usize = children
        .into_iter()
        .map(|t| usize::from(t.join().unwrap()))
        .sum();
    assert_eq!(wins, 1);
    assert_eq!(d.open().generation().unwrap(), 2);
}
#[test]
fn management_audit_is_canonical_state() {
    let d = D::registered();
    d.open().update(2, 1, NOW).unwrap();
    d.open().revoke(3, 2, NOW).unwrap();
    let e = d.open().events().unwrap();
    assert_eq!(
        e.iter().map(|e| e.action.as_str()).collect::<Vec<_>>(),
        vec!["register", "update", "revoke"]
    );
    assert_eq!(e[2].revision, 3);
}
#[test]
fn audit_tampering_detected() {
    let d = D::registered();
    let p = d.data.join("registry.json");
    let mut v: serde_json::Value = serde_json::from_slice(&fs::read(&p).unwrap()).unwrap();
    v["events"][0]["at_utc"] = serde_json::json!("1970-01-01T00:00:10.000Z");
    fs::write(p, serde_json::to_vec(&v).unwrap()).unwrap();
    assert!(Registry::open(&d.data, &d.witness).is_err());
}
#[test]
fn audit_save_failure_preserves_old() {
    let d = D::registered();
    let before = fs::read(d.data.join("registry.json")).unwrap();
    let r = d.open();
    let e = r.change_with_hook("update", 2, 1, NOW, &|p| {
        if p == "transaction.json:partial" {
            Err("synthetic_io_failure")
        } else {
            Ok(())
        }
    });
    assert!(e.is_err());
    assert_eq!(fs::read(d.data.join("registry.json")).unwrap(), before);
    denied(&r.run(
        &produce(Scenario::Registered, 1),
        &d.consumer,
        "r1",
        NOW,
        7000,
        TARGET,
    ));
    drop(r);
    Registry::recover(&d.data, &d.witness, NOW).unwrap();
    assert_eq!(d.open().events().unwrap().last().unwrap().action, "recover");
}
#[test]
fn interrupted_revoke_never_implicitly_retries() {
    let d = D::registered();
    let r = d.open();
    assert!(
        r.change_with_hook(
            "revoke",
            2,
            1,
            NOW,
            &|p| if p == "registry.json:after_rename" {
                Err("synthetic_stop")
            } else {
                Ok(())
            }
        )
        .is_err()
    );
    drop(r);
    assert!(Registry::open(&d.data, &d.witness).is_err());
    Registry::recover(&d.data, &d.witness, NOW).unwrap();
    let e = d.open().events().unwrap();
    assert!(!e.iter().any(|e| e.action == "revoke"));
    assert_eq!(e.last().unwrap().action, "recover");
}
#[test]
fn acknowledged_revoke_survives_interruption() {
    let d = D::registered();
    let r = d.open();
    assert!(
        r.change_with_hook("revoke", 2, 1, NOW, &|p| if p == "head.json:committed" {
            Err("synthetic_stop")
        } else {
            Ok(())
        })
        .is_err()
    );
    drop(r);
    assert!(Registry::open(&d.data, &d.witness).is_err());
    Registry::recover(&d.data, &d.witness, NOW).unwrap();
    denied(&d.run(2));
}
#[test]
fn malformed_transaction_cannot_recover() {
    let d = D::registered();
    fs::write(d.data.join("transaction.json"), b"{").unwrap();
    fs::set_permissions(
        d.data.join("transaction.json"),
        fs::Permissions::from_mode(0o600),
    )
    .unwrap();
    assert!(Registry::recover(&d.data, &d.witness, NOW).is_err());
}
#[test]
fn symlink_pending_cannot_recover() {
    let d = D::registered();
    symlink(
        d.witness.join("head.json"),
        d.data.join(".registry.pending"),
    )
    .unwrap();
    assert!(Registry::recover(&d.data, &d.witness, NOW).is_err());
}
#[test]
fn recovery_not_needed_no_changes() {
    let d = D::registered();
    assert!(Registry::recover(&d.data, &d.witness, NOW).is_err());
    assert_eq!(d.open().generation().unwrap(), 1);
}
#[test]
fn invalid_recovery_time_preserves_evidence() {
    let d = D::registered();
    let r = d.open();
    assert!(
        r.change_with_hook("update", 2, 1, NOW, &|p| if p == "registry.json:partial" {
            Err("stop")
        } else {
            Ok(())
        })
        .is_err()
    );
    drop(r);
    let tx = fs::read(d.data.join("transaction.json")).unwrap();
    assert!(Registry::recover(&d.data, &d.witness, "invalid").is_err());
    assert_eq!(fs::read(d.data.join("transaction.json")).unwrap(), tx);
}
// A separate executable test process performs management/reload/verification only.
#[test]
#[ignore]
fn registry_child() {
    let Some(data) = std::env::var_os("RIALO_REG_TEST_DATA") else {
        return;
    };
    let witness = PathBuf::from(std::env::var_os("RIALO_REG_TEST_WITNESS").unwrap());
    let data = PathBuf::from(data);
    let action = std::env::var("RIALO_REG_TEST_ACTION").unwrap();
    let r = Registry::open(&data, &witness).unwrap();
    match action.as_str() {
        "register" => r.register(FIXTURE, 0, NOW).unwrap(),
        "revoke" => r.revoke(2, 1, NOW).unwrap(),
        "read_registered" => assert_eq!(r.events().unwrap()[0].action, "register"),
        "read_revoked" => assert_eq!(r.events().unwrap().last().unwrap().action, "revoke"),
        "crash" => {
            let point = std::env::var("RIALO_REG_TEST_POINT").unwrap();
            let marker = PathBuf::from(std::env::var_os("RIALO_REG_TEST_MARKER").unwrap());
            r.change_with_hook("revoke", 2, 1, NOW, &|p| {
                if p == point {
                    fs::write(&marker, b"ready").unwrap();
                    loop {
                        std::thread::park();
                    }
                }
                Ok(())
            })
            .unwrap();
        }
        _ => panic!("unknown isolated test action"),
    }
}
fn child(d: &D, action: &str) -> Command {
    let mut c = Command::new(std::env::current_exe().unwrap());
    c.args(["--ignored", "--exact", "registry_child"])
        .env("RIALO_REG_TEST_DATA", &d.data)
        .env("RIALO_REG_TEST_WITNESS", &d.witness)
        .env("RIALO_REG_TEST_ACTION", action)
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    c
}
#[test]
fn real_process_exit_restart_preserves_revocation() {
    let d = D::init();
    for a in ["register", "read_registered", "revoke", "read_revoked"] {
        assert!(child(&d, a).status().unwrap().success(), "{a}");
    }
    denied(&d.run(2));
}
#[test]
fn actual_sigkill_at_all_write_boundaries() {
    let mut points = vec![];
    for name in ["transaction.json", "registry.json", "head.json"] {
        for phase in [
            "created",
            "partial",
            "before_fsync",
            "after_fsync",
            "before_rename",
            "after_rename",
            "committed",
        ] {
            points.push(format!("{name}:{phase}"));
        }
    }
    for point in points {
        let d = D::registered();
        let marker = d.root.join("marker");
        let mut c = child(&d, "crash")
            .env("RIALO_REG_TEST_POINT", &point)
            .env("RIALO_REG_TEST_MARKER", &marker)
            .spawn()
            .unwrap();
        let start = Instant::now();
        while fs::read(&marker).ok().as_deref() != Some(b"ready") {
            if start.elapsed() > Duration::from_secs(12) {
                let _ = c.kill();
                let _ = c.wait();
                panic!("missing checkpoint {point}");
            }
            std::thread::sleep(Duration::from_millis(3));
        }
        c.kill().unwrap();
        c.wait().unwrap();
        assert!(Registry::open(&d.data, &d.witness).is_err(), "{point}");
        Registry::recover(&d.data, &d.witness, NOW).unwrap_or_else(|e| panic!("{point}: {e}"));
        let r = d.open();
        let es = r.events().unwrap();
        let committed = point == "head.json:after_rename" || point == "head.json:committed";
        assert_eq!(
            es.iter().any(|e| e.action == "revoke"),
            committed,
            "{point}"
        );
        assert_eq!(es.last().unwrap().action, "recover");
    }
}

#[test]
fn persisted_registration_metadata_is_bound() {
    let d = D::registered();
    let p = d.data.join("registry.json");
    let mut v: serde_json::Value = serde_json::from_slice(&fs::read(&p).unwrap()).unwrap();
    assert_eq!(v["mock_policy"].as_str().unwrap().as_bytes(), FIXTURE);
    v["mock_policy"] = serde_json::json!("{}");
    fs::write(p, serde_json::to_vec(&v).unwrap()).unwrap();
    assert!(Registry::open(&d.data, &d.witness).is_err());
}
#[test]
fn audit_capacity_fail_closed() {
    let d = D::registered();
    for revision in 2..=128 {
        d.open().update(revision, revision - 1, NOW).unwrap();
    }
    assert_eq!(d.open().update(129, 128, NOW), Err("registry_audit_full"));
    assert_eq!(d.open().generation().unwrap(), 128);
}
#[test]
fn rejected_registry_update_preserves_consumer_data() {
    let d = D::registered();
    assert_eq!(d.run(1)["status"], "complete");
    let p = d.consumer.join("data/observation.json");
    let before = fs::read(&p).unwrap();
    let r = d.open();
    assert!(
        r.change_with_hook("update", 2, 1, NOW, &|p| if p == "registry.json:partial" {
            Err("stop")
        } else {
            Ok(())
        })
        .is_err()
    );
    denied(&r.run(
        &produce(Scenario::RegisteredSecond, 2),
        &d.consumer,
        "r2",
        NOW,
        7000,
        TARGET,
    ));
    assert_eq!(fs::read(p).unwrap(), before);
}
