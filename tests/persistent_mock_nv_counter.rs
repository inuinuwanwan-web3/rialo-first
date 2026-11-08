#[path = "../examples/support/persistent_mock_nv_counter.rs"]
mod durable;
use durable::{
    PersistentMockCounter as Disk,
    model::{
        MockNvCounterAnchor as Anchor,
        registry::{
            Registry,
            verifier::{
                FIXTURE,
                adapter::{Scenario, produce},
            },
        },
    },
};
use std::{
    fs,
    os::unix::fs::{PermissionsExt, symlink},
    path::PathBuf,
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
};
const NOW: &str = "1970-01-01T00:00:09.000Z";
static NEXT: AtomicU64 = AtomicU64::new(0);
struct F {
    root: PathBuf,
    data: PathBuf,
    witness: PathBuf,
    store: PathBuf,
    audit: PathBuf,
    pin: String,
}
impl F {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "rialo-durable-nv-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        ));
        fs::create_dir(&root).unwrap();
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
        let data = root.join("data");
        let witness = root.join("witness");
        let store = root.join("anchor");
        let audit = root.join("audit");
        for d in [&data, &witness, &store, &audit] {
            fs::create_dir(d).unwrap();
            fs::set_permissions(d, fs::Permissions::from_mode(0o700)).unwrap();
        }
        Registry::initialize(&data, &witness).unwrap();
        let r = Registry::open(&data, &witness).unwrap();
        r.register(FIXTURE, 0, NOW).unwrap();
        let a = Anchor::enroll_for_test(&r).unwrap();
        let d = Disk::open(&store).unwrap();
        let b = d.candidate(&a, None).unwrap();
        let pin = Disk::candidate_pin(&b);
        d.save(&b, None, &pin, &|_| Ok(())).unwrap();
        Self {
            root,
            data,
            witness,
            store,
            audit,
            pin,
        }
    }
    fn registry(&self) -> Registry {
        Registry::open(&self.data, &self.witness).unwrap()
    }
    fn load(&self) -> Anchor {
        Disk::open(&self.store).unwrap().load(&self.pin).unwrap()
    }
    fn next(&self, a: &Anchor) -> (Vec<u8>, String) {
        let b = Disk::open(&self.store)
            .unwrap()
            .candidate(a, Some(&self.pin))
            .unwrap();
        let p = Disk::candidate_pin(&b);
        (b, p)
    }
    fn save(&mut self, a: &Anchor) {
        let (b, p) = self.next(a);
        Disk::open(&self.store)
            .unwrap()
            .save(&b, Some(&self.pin), &p, &|_| Ok(()))
            .unwrap();
        self.pin = p;
    }
    fn update(&self) {
        self.registry().update(2, 1, NOW).unwrap();
    }
    fn child(&self, mode: &str, pin: &str, after: &str, point: &str) -> std::process::Output {
        Command::new(std::env::current_exe().unwrap())
            .args(["--ignored", "--exact", "process_driver", "--nocapture"])
            .env("RIALO_DURABLE_FIXTURE", &self.root)
            .env("RIALO_DURABLE_MODE", mode)
            .env("RIALO_DURABLE_PIN", pin)
            .env("RIALO_DURABLE_AFTER", after)
            .env("RIALO_DURABLE_STOP", point)
            .output()
            .unwrap()
    }
    fn candidate_file(&self, b: &[u8]) {
        fs::write(self.root.join("candidate.json"), b).unwrap();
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
impl Drop for F {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}
#[test]
#[ignore = "internal child driver; invoked only by isolated parent tests"]
fn process_driver() {
    let root = PathBuf::from(std::env::var("RIALO_DURABLE_FIXTURE").unwrap());
    let mode = std::env::var("RIALO_DURABLE_MODE").unwrap();
    let pin = std::env::var("RIALO_DURABLE_PIN").unwrap();
    let after = std::env::var("RIALO_DURABLE_AFTER").unwrap();
    let point = std::env::var("RIALO_DURABLE_STOP").unwrap();
    let disk = Disk::open(&root.join("anchor")).unwrap();
    if mode == "save" {
        let b = fs::read(root.join("candidate.json")).unwrap();
        disk.save(&b, Some(&pin), &after, &|p| {
            if p == point {
                unsafe extern "C" {
                    fn kill(pid: i32, sig: i32) -> i32;
                }
                unsafe {
                    kill(std::process::id() as i32, 9);
                };
                panic!("self kill failed");
            }
            Ok(())
        })
        .unwrap();
    } else if mode == "recover" {
        let mut anchor = disk.load(&pin).unwrap();
        let r = Registry::open(&root.join("data"), &root.join("witness")).unwrap();
        anchor.recover_for_test(&r).unwrap();
        let bytes = disk.candidate(&anchor, Some(&pin)).unwrap();
        assert_eq!(Disk::candidate_pin(&bytes), after);
        disk.save(&bytes, Some(&pin), &after, &|_| Ok(())).unwrap();
    } else if mode == "recover-denied" {
        let mut anchor = disk.load(&pin).unwrap();
        let r = Registry::open(&root.join("data"), &root.join("witness")).unwrap();
        assert_eq!(anchor.recover_for_test(&r), Err("no_pending_update"));
    } else {
        let result = disk.load(&pin).and_then(|a| {
            let r = Registry::open(&root.join("data"), &root.join("witness"))?;
            let out = a.run(
                &r,
                &produce(Scenario::Registered, 1),
                &root.join("audit"),
                "child-read",
                NOW,
                7000,
                "11111111111111111111111111111111",
            );
            Ok(out["consumer_invoked"] == true)
        });
        let admitted = result.unwrap_or(false);
        assert_eq!(admitted, mode == "allow");
    }
}
#[test]
fn normal_save_restart() {
    let f = F::new();
    assert!(f.child("allow", &f.pin, "", "").status.success());
}
fn crash(point: &str, renamed: bool) {
    use std::os::unix::process::ExitStatusExt;
    let f = F::new();
    let mut a = f.load();
    f.update();
    a.prepare_for_test(&f.registry()).unwrap();
    let (b, next) = f.next(&a);
    f.candidate_file(&b);
    let child = f.child("save", &f.pin, &next, &format!("anchor.json:{point}"));
    assert_eq!(child.status.signal(), Some(9));
    assert!(f.child("deny", &f.pin, "", "").status.success());
    let d = Disk::open(&f.store).unwrap();
    let approved = if renamed { &next } else { &f.pin };
    let recovered = d.recover_stage(approved).unwrap();
    assert!(recovered.check(&f.registry()).is_err()); // never call incomplete work successful
    assert!(d.load(approved).is_ok());
}
#[test]
fn crash_after_temp_creation() {
    crash("created", false);
}
#[test]
fn crash_during_write() {
    crash("partial", false);
}
#[test]
fn crash_before_fsync() {
    crash("before_fsync", false);
}
#[test]
fn crash_before_atomic_rename() {
    crash("before_rename", false);
}
#[test]
fn crash_after_save_before_confirm() {
    crash("after_rename", true);
}
#[test]
fn crash_after_durable_save() {
    crash("committed", true);
}
#[test]
fn persisted_increment_explicit_completion_once() {
    use std::os::unix::process::ExitStatusExt;
    let mut f = F::new();
    let mut a = f.load();
    f.update();
    a.prepare_for_test(&f.registry()).unwrap();
    f.save(&a);
    a = f.load();
    a.increment_for_test().unwrap();
    let (b, next) = f.next(&a);
    f.candidate_file(&b);
    assert_eq!(
        f.child("save", &f.pin, &next, "anchor.json:after_rename")
            .status
            .signal(),
        Some(9)
    );
    assert!(Disk::open(&f.store).unwrap().load(&f.pin).is_err());
    f.pin = next; // explicit approval of the candidate pin retained BEFORE the child was launched
    assert!(f.child("deny", &f.pin, "", "").status.success());
    let mut recovered = f.load();
    assert_eq!(
        recovered.recover_for_test(&f.registry()),
        Ok("COMPLETED_FROM_RETAINED_INTENT")
    );
    let count = recovered.counter();
    let (_, final_pin) = f.next(&recovered);
    assert!(f.child("recover", &f.pin, &final_pin, "").status.success());
    f.pin = final_pin;
    assert!(f.child("recover-denied", &f.pin, "", "").status.success());
    assert_eq!(f.load().counter(), count);
    assert!(f.load().check(&f.registry()).is_ok());
}
#[test]
fn stale_intent_replay_denied() {
    let mut f = F::new();
    let mut a = f.load();
    f.update();
    a.prepare_for_test(&f.registry()).unwrap();
    let (b, p) = f.next(&a);
    f.save(&a);
    assert!(
        Disk::open(&f.store)
            .unwrap()
            .save(&b, Some(&f.pin), &p, &|_| Ok(()))
            .is_err()
    );
}
#[test]
fn disk_rollback_rejected_after_restart() {
    let mut f = F::new();
    let old = fs::read(f.store.join("anchor.json")).unwrap();
    let mut a = f.load();
    f.update();
    a.prepare_for_test(&f.registry()).unwrap();
    f.save(&a);
    fs::write(f.store.join("anchor.json"), old).unwrap();
    assert!(f.child("deny", &f.pin, "", "").status.success());
}
#[test]
fn intent_tamper_denied() {
    let mut f = F::new();
    let mut a = f.load();
    f.update();
    a.prepare_for_test(&f.registry()).unwrap();
    f.save(&a);
    let p = f.store.join("anchor.json");
    let text = fs::read_to_string(&p)
        .unwrap()
        .replace("\"counter\":1", "\"counter\":9");
    fs::write(p, text).unwrap();
    assert!(f.child("deny", &f.pin, "", "").status.success());
}
#[test]
fn registry_checkpoint_rollback_denied_after_restart() {
    let mut f = F::new();
    let old = f.backup();
    let mut a = f.load();
    f.update();
    a.prepare_for_test(&f.registry()).unwrap();
    f.save(&a);
    a.increment_for_test().unwrap();
    f.save(&a);
    a.finish_for_test(&f.registry()).unwrap();
    f.save(&a);
    f.restore(&old);
    assert!(f.child("deny", &f.pin, "", "").status.success());
}
#[test]
fn mismatched_checkpoint_blocks_child() {
    let f = F::new();
    fs::write(f.witness.join("head.json"), b"{").unwrap();
    assert!(f.child("deny", &f.pin, "", "").status.success());
}
#[test]
fn counter_jump_persist_rejected() {
    let f = F::new();
    let mut a = f.load();
    a.corrupt_counter_for_attack(20);
    assert!(f.next_checked(&a).is_err());
}
impl F {
    fn next_checked(&self, a: &Anchor) -> Result<Vec<u8>, &'static str> {
        Disk::open(&self.store)?.candidate(a, Some(&self.pin))
    }
}
#[test]
fn corrupt_json_denied() {
    let f = F::new();
    fs::write(f.store.join("anchor.json"), b"{").unwrap();
    assert!(f.child("deny", &f.pin, "", "").status.success());
}
#[test]
fn symlink_destination_denied() {
    let f = F::new();
    let p = f.store.join("anchor.json");
    let bytes = fs::read(&p).unwrap();
    fs::remove_file(&p).unwrap();
    fs::write(f.root.join("other"), &bytes).unwrap();
    symlink(f.root.join("other"), p).unwrap();
    assert!(Disk::open(&f.store).unwrap().load(&f.pin).is_err());
    assert_eq!(fs::read(f.root.join("other")).unwrap(), bytes);
}
#[test]
fn path_traversal_denied() {
    let f = F::new();
    assert!(Disk::open(&f.store.join("..").join("anchor")).is_err());
}
#[test]
fn concurrent_open_denied() {
    let f = F::new();
    let _held = Disk::open(&f.store).unwrap();
    assert!(Disk::open(&f.store).is_err());
}
#[test]
fn failed_update_keeps_committed_bytes() {
    let f = F::new();
    let old = fs::read(f.store.join("anchor.json")).unwrap();
    let mut a = f.load();
    f.update();
    a.prepare_for_test(&f.registry()).unwrap();
    let (b, p) = f.next(&a);
    let d = Disk::open(&f.store).unwrap();
    assert!(
        d.save(&b, Some(&f.pin), &p, &|_| Err("injected_failure"))
            .is_err()
    );
    assert_eq!(fs::read(f.store.join("anchor.json")).unwrap(), old);
    assert!(d.load(&f.pin).is_err());
    assert!(d.recover_stage(&f.pin).is_ok());
}
#[test]
fn no_auto_enrollment_over_existing_store() {
    let f = F::new();
    let a = f.load();
    assert!(Disk::open(&f.store).unwrap().candidate(&a, None).is_err());
}
#[test]
fn limitation_whole_disk_and_pin_restore_not_protected() {
    let mut f = F::new();
    let old = fs::read(f.store.join("anchor.json")).unwrap();
    let pin = f.pin.clone();
    let reg = f.backup();
    let mut a = f.load();
    f.update();
    a.prepare_for_test(&f.registry()).unwrap();
    f.save(&a);
    fs::write(f.store.join("anchor.json"), old).unwrap();
    f.restore(&reg);
    assert!(f.child("allow", &pin, "", "").status.success()); /* NOT PROTECTED */
}

#[test]
fn stale_model_cannot_be_wrapped_in_new_sequence() {
    let mut f = F::new();
    let old = f.load();
    let mut a = old.clone();
    f.update();
    a.prepare_for_test(&f.registry()).unwrap();
    f.save(&a);
    a.increment_for_test().unwrap();
    f.save(&a);
    a.finish_for_test(&f.registry()).unwrap();
    f.save(&a);
    assert!(f.next_checked(&old).is_err());
}
#[test]
fn duplicate_completion_is_not_new_update() {
    let f = F::new();
    let a = f.load();
    assert!(f.next_checked(&a).is_err());
}
#[test]
fn independently_rehashed_impossible_intent_is_rejected() {
    let mut f = F::new();
    let mut a = f.load();
    f.update();
    a.prepare_for_test(&f.registry()).unwrap();
    f.save(&a);
    let path = f.store.join("anchor.json");
    let mut v: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    v["anchor"]["pending"]["next"]["counter"] = serde_json::json!(42);
    let bytes = serde_json::to_vec(&v).unwrap();
    fs::write(path, &bytes).unwrap();
    assert!(
        Disk::open(&f.store)
            .unwrap()
            .load(&Disk::candidate_pin(&bytes))
            .is_err()
    );
}
