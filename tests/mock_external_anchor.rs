#[path = "../examples/support/mock_external_anchor.rs"]
mod external;
use external::{
    ExternalAnchorReader, MockAdmin, MockExternalAnchor as Service, Operation,
    durable::{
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
    },
};
use std::{
    fs,
    os::unix::{fs::PermissionsExt, process::ExitStatusExt},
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
    local: PathBuf,
    authority: PathBuf,
    audit: PathBuf,
    local_pin: String,
    tip: String,
    serial: u64,
}
impl F {
    fn new(registered: bool) -> Self {
        let root = std::env::temp_dir().join(format!(
            "rialo-external-mock-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        ));
        fs::create_dir(&root).unwrap();
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
        let data = root.join("data");
        let witness = root.join("witness");
        let local = root.join("local");
        let authority = root.join("authority");
        let audit = root.join("audit");
        for p in [&data, &witness, &local, &authority, &audit] {
            fs::create_dir(p).unwrap();
            fs::set_permissions(p, fs::Permissions::from_mode(0o700)).unwrap();
        }
        Registry::initialize(&data, &witness).unwrap();
        let r = Registry::open(&data, &witness).unwrap();
        r.register(FIXTURE, 0, NOW).unwrap();
        let a = Anchor::enroll_for_test(&r).unwrap();
        let d = Disk::open(&local).unwrap();
        let b = d.candidate(&a, None).unwrap();
        let local_pin = Disk::candidate_pin(&b);
        d.save(&b, None, &local_pin, &|_| Ok(())).unwrap();
        drop(d);
        drop(r);
        let tip = Service::initialize_for_test(&authority, &MockAdmin::for_test()).unwrap();
        let mut f = Self {
            root,
            data,
            witness,
            local,
            authority,
            audit,
            local_pin,
            tip,
            serial: 0,
        };
        if registered {
            f.change(Operation::Register { snapshot: b });
        }
        f
    }
    fn registry(&self) -> Registry {
        Registry::open(&self.data, &self.witness).unwrap()
    }
    fn service(&self) -> Service {
        Service::open(&self.authority, &self.tip).unwrap()
    }
    fn change(&mut self, op: Operation) {
        self.serial += 1;
        let mut s = self.service();
        let m = s
            .plan(
                &MockAdmin::for_test(),
                s.revision().unwrap(),
                &format!("op-{}", self.serial),
                op,
            )
            .unwrap();
        self.tip = s.apply(&MockAdmin::for_test(), m).unwrap();
    }
    fn load(&self) -> Anchor {
        Disk::open(&self.local)
            .unwrap()
            .load(&self.local_pin)
            .unwrap()
    }
    fn candidate(&self, a: &Anchor) -> (Vec<u8>, String) {
        let b = Disk::open(&self.local)
            .unwrap()
            .candidate(a, Some(&self.local_pin))
            .unwrap();
        let p = Disk::candidate_pin(&b);
        (b, p)
    }
    fn prepare(&mut self, a: &Anchor) -> (String, Vec<u8>, String) {
        let (b, p) = self.candidate(a);
        self.change(Operation::Prepare {
            snapshot: b.clone(),
        });
        (format!("op-{}", self.serial), b, p)
    }
    fn advance(&mut self, a: &Anchor) {
        let (id, b, p) = self.prepare(a);
        Disk::open(&self.local)
            .unwrap()
            .save(&b, Some(&self.local_pin), &p, &|_| Ok(()))
            .unwrap();
        self.local_pin = p;
        let mut s = self.service();
        self.serial += 1;
        self.tip = s
            .reconcile_for_test(
                &MockAdmin::for_test(),
                &id,
                &Disk::open(&self.local).unwrap(),
                &format!("op-{}", self.serial),
            )
            .unwrap();
    }
    fn check_consumer(&self, allowed: bool) {
        let v = self.service().run(
            "fixture-anchor",
            &Disk::open(&self.local).unwrap(),
            &self.registry(),
            &produce(Scenario::Registered, 1),
            &self.audit,
            "read",
            NOW,
            7000,
            "11111111111111111111111111111111",
        );
        assert_eq!(v["consumer_invoked"], allowed);
        assert_eq!(v["production_use_allowed"], false);
    }
    fn backup(&self) -> (Vec<u8>, Vec<u8>, Vec<u8>) {
        (
            fs::read(self.data.join("registry.json")).unwrap(),
            fs::read(self.witness.join("head.json")).unwrap(),
            fs::read(self.local.join("anchor.json")).unwrap(),
        )
    }
    fn restore(&self, b: &(Vec<u8>, Vec<u8>, Vec<u8>)) {
        fs::write(self.data.join("registry.json"), &b.0).unwrap();
        fs::write(self.witness.join("head.json"), &b.1).unwrap();
        fs::write(self.local.join("anchor.json"), &b.2).unwrap();
    }
    fn begin_model(&self) -> Anchor {
        let mut a = self.load();
        self.registry().update(2, 1, NOW).unwrap();
        a.prepare_for_test(&self.registry()).unwrap();
        a
    }
    fn complete(&mut self) {
        let mut a = self.begin_model();
        self.advance(&a);
        a.increment_for_test().unwrap();
        self.advance(&a);
        a.finish_for_test(&self.registry()).unwrap();
        self.advance(&a);
    }
    fn child(&self, mode: &str, next: &str, stop: &str) -> std::process::Output {
        Command::new(std::env::current_exe().unwrap())
            .args(["--ignored", "--exact", "authority_child", "--nocapture"])
            .env("RIALO_EXTERNAL_ROOT", &self.root)
            .env("RIALO_EXTERNAL_TIP", &self.tip)
            .env("RIALO_EXTERNAL_MODE", mode)
            .env("RIALO_EXTERNAL_NEXT", next)
            .env("RIALO_EXTERNAL_STOP", stop)
            .output()
            .unwrap()
    }
}
impl Drop for F {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}
#[test]
#[ignore = "Internal isolated child driver; explicitly launched by parents, not counted as success"]
fn authority_child() {
    let root = PathBuf::from(std::env::var("RIALO_EXTERNAL_ROOT").unwrap());
    let tip = std::env::var("RIALO_EXTERNAL_TIP").unwrap();
    let mode = std::env::var("RIALO_EXTERNAL_MODE").unwrap();
    let mut s = Service::open(&root.join("authority"), &tip).unwrap();
    if mode == "publish" {
        let b = fs::read(root.join("mutation.json")).unwrap();
        let next = std::env::var("RIALO_EXTERNAL_NEXT").unwrap();
        let stop = std::env::var("RIALO_EXTERNAL_STOP").unwrap();
        s.publish(&MockAdmin::for_test(), &b, &next, &|p| {
            if p == stop {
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
    } else if mode == "reconcile" {
        s.reconcile_for_test(
            &MockAdmin::for_test(),
            "op-2",
            &Disk::open(&root.join("local")).unwrap(),
            "recovery-commit",
        )
        .unwrap();
    } else {
        let d = Disk::open(&root.join("local")).unwrap();
        let r = Registry::open(&root.join("data"), &root.join("witness")).unwrap();
        let v = s.run(
            "fixture-anchor",
            &d,
            &r,
            &produce(Scenario::Registered, 1),
            &root.join("audit"),
            "child",
            NOW,
            7000,
            "11111111111111111111111111111111",
        );
        assert_eq!(v["consumer_invoked"], mode == "allow");
    }
}
#[test]
fn normal_registration() {
    let f = F::new(true);
    assert_eq!(f.service().revision(), Ok(1));
    assert_eq!(
        f.service().expected_digest("fixture-anchor"),
        Ok(f.local_pin.clone())
    );
    f.check_consumer(true);
}
#[test]
fn normal_update() {
    let mut f = F::new(true);
    f.complete();
    assert_eq!(f.service().revision(), Ok(7));
    let d = Disk::open(&f.local).unwrap();
    let a = f
        .service()
        .confirm_local_for_test("fixture-anchor", &d)
        .unwrap();
    assert_eq!(a.counter(), 1);
    assert!(a.check(&f.registry()).is_ok());
}
#[test]
fn normal_revocation() {
    let mut f = F::new(true);
    f.change(Operation::Revoke);
    assert_eq!(
        f.service().expected_digest("fixture-anchor"),
        Err("revoked_anchor")
    );
    f.check_consumer(false);
}
#[test]
fn restart_reconcile() {
    let f = F::new(true);
    assert!(f.child("allow", "", "").status.success());
}
#[test]
fn unregistered_anchor_denied() {
    let f = F::new(false);
    assert_eq!(
        f.service().expected_digest("fixture-anchor"),
        Err("unregistered_anchor")
    );
    f.check_consumer(false);
}
#[test]
fn unknown_namespace_denied() {
    let f = F::new(true);
    assert_eq!(
        f.service().expected_digest("other"),
        Err("unknown_namespace")
    );
}
#[test]
fn old_revision_denied() {
    let f = F::new(true);
    assert!(
        f.service()
            .plan(&MockAdmin::for_test(), 0, "stale", Operation::Revoke)
            .is_err()
    );
}
#[test]
fn duplicate_registration_denied() {
    let f = F::new(true);
    let bytes = fs::read(f.local.join("anchor.json")).unwrap();
    assert!(
        f.service()
            .plan(
                &MockAdmin::for_test(),
                1,
                "again",
                Operation::Register { snapshot: bytes }
            )
            .is_err()
    );
}
#[test]
fn revoked_anchor_cannot_reregister() {
    let mut f = F::new(true);
    f.change(Operation::Revoke);
    let bytes = fs::read(f.local.join("anchor.json")).unwrap();
    assert!(
        f.service()
            .plan(
                &MockAdmin::for_test(),
                2,
                "again",
                Operation::Register { snapshot: bytes }
            )
            .is_err()
    );
}
#[test]
fn pending_blocks_consumer() {
    let mut f = F::new(true);
    let a = f.begin_model();
    f.prepare(&a);
    f.check_consumer(false);
}
#[test]
fn commit_without_local_candidate_denied() {
    let mut f = F::new(true);
    let a = f.begin_model();
    let (id, _, _) = f.prepare(&a);
    assert!(
        f.service()
            .reconcile_for_test(
                &MockAdmin::for_test(),
                &id,
                &Disk::open(&f.local).unwrap(),
                "commit"
            )
            .is_err()
    );
}
#[test]
fn wrong_intent_denied() {
    let mut f = F::new(true);
    let a = f.begin_model();
    f.prepare(&a);
    assert!(
        f.service()
            .plan(
                &MockAdmin::for_test(),
                2,
                "bad",
                Operation::Commit {
                    update_id: "other".into()
                }
            )
            .is_err()
    );
}
#[test]
fn duplicate_commit_denied() {
    let mut f = F::new(true);
    let a = f.begin_model();
    f.advance(&a);
    assert!(
        f.service()
            .plan(
                &MockAdmin::for_test(),
                3,
                "repeat",
                Operation::Commit {
                    update_id: "op-2".into()
                }
            )
            .is_err()
    );
}
#[test]
fn duplicate_request_denied() {
    let f = F::new(true);
    assert!(
        f.service()
            .plan(&MockAdmin::for_test(), 1, "op-1", Operation::Revoke)
            .is_err()
    );
}
#[test]
fn stale_digest_snapshot_denied() {
    let mut f = F::new(true);
    let old = fs::read(f.local.join("anchor.json")).unwrap();
    let a = f.begin_model();
    f.advance(&a);
    assert!(
        f.service()
            .plan(
                &MockAdmin::for_test(),
                3,
                "old",
                Operation::Prepare { snapshot: old }
            )
            .is_err()
    );
}
#[test]
fn registry_checkpoint_rollback_denied() {
    let mut f = F::new(true);
    let old = f.backup();
    f.complete();
    fs::write(f.data.join("registry.json"), &old.0).unwrap();
    fs::write(f.witness.join("head.json"), &old.1).unwrap();
    f.check_consumer(false);
}
#[test]
fn local_whole_store_rollback_denied() {
    let mut f = F::new(true);
    let old = f.backup();
    f.complete();
    f.restore(&old);
    assert!(f.child("deny", "", "").status.success());
}
#[test]
fn authority_tamper_denied() {
    let f = F::new(true);
    fs::write(f.authority.join("authority.json"), b"{").unwrap();
    assert!(Service::open(&f.authority, &f.tip).is_err());
}
#[test]
fn authority_rollback_with_retained_tip_denied() {
    let mut f = F::new(true);
    let old = fs::read(f.authority.join("authority.json")).unwrap();
    f.change(Operation::Revoke);
    fs::write(f.authority.join("authority.json"), old).unwrap();
    assert!(Service::open(&f.authority, &f.tip).is_err());
}
#[test]
fn aborted_authority_still_rejects_local_new_state() {
    let mut f = F::new(true);
    let a = f.begin_model();
    let (id, b, p) = f.prepare(&a);
    Disk::open(&f.local)
        .unwrap()
        .save(&b, Some(&f.local_pin), &p, &|_| Ok(()))
        .unwrap();
    f.change(Operation::Abort { update_id: id });
    f.check_consumer(false);
}
#[test]
fn concurrent_authority_management_denied() {
    let f = F::new(true);
    let _held = f.service();
    assert!(Service::open(&f.authority, &f.tip).is_err());
}
fn crash_authority(point: &str) {
    let mut f = F::new(true);
    let a = f.begin_model();
    let (id, b, p) = f.prepare(&a);
    Disk::open(&f.local)
        .unwrap()
        .save(&b, Some(&f.local_pin), &p, &|_| Ok(()))
        .unwrap();
    f.local_pin = p;
    let s = f.service();
    let m = s
        .plan(
            &MockAdmin::for_test(),
            2,
            "recovery-commit",
            Operation::Commit { update_id: id },
        )
        .unwrap();
    let next = m.expected_digest();
    fs::write(f.root.join("mutation.json"), m.bytes()).unwrap();
    drop(s);
    assert_eq!(
        f.child("publish", &next, &format!("authority.json:{point}"))
            .status
            .signal(),
        Some(9)
    );
    if point == "after_rename" {
        assert!(Service::open(&f.authority, &f.tip).is_err());
        f.tip = next.clone();
    } else {
        assert!(Service::open(&f.authority, &f.tip).is_err());
        Service::recover_stage(&f.authority, &f.tip, &MockAdmin::for_test()).unwrap();
    }
    assert!(f.child("deny", "", "").status.success());
    if point != "after_rename" {
        assert!(f.child("reconcile", "", "").status.success());
        f.tip = next.clone();
    }
    assert_eq!(f.service().revision(), Ok(3));
}
#[test]
fn crash_during_authority_write() {
    crash_authority("partial");
}
#[test]
fn crash_before_authority_commit() {
    crash_authority("before_rename");
}
#[test]
fn crash_after_authority_rename() {
    crash_authority("after_rename");
}
#[test]
fn limitation_entire_authority_and_tip_rollback_not_protected() {
    let mut f = F::new(true);
    let old = f.backup();
    let auth = fs::read(f.authority.join("authority.json")).unwrap();
    let tip = f.tip.clone();
    f.change(Operation::Revoke);
    f.restore(&old);
    fs::write(f.authority.join("authority.json"), auth).unwrap();
    f.tip = tip;
    assert!(f.child("allow", "", "").status.success());
}

#[test]
fn rehashed_invalid_revision_still_denied() {
    let f = F::new(true);
    let path = f.authority.join("authority.json");
    let mut h: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    h["events"][0]["revision"] = serde_json::json!(9);
    let bytes = serde_json::to_vec(&h).unwrap();
    fs::write(path, &bytes).unwrap();
    assert!(Service::open(&f.authority, &Disk::candidate_pin(&bytes)).is_err());
}
#[test]
fn revocation_while_pending_is_terminal() {
    let mut f = F::new(true);
    let a = f.begin_model();
    f.prepare(&a);
    f.change(Operation::Revoke);
    f.check_consumer(false);
    assert!(
        f.service()
            .plan(
                &MockAdmin::for_test(),
                3,
                "finish",
                Operation::Commit {
                    update_id: "op-2".into()
                }
            )
            .is_err()
    );
}
#[test]
fn stale_management_plan_cannot_publish_twice() {
    let f = F::new(true);
    let mut s = f.service();
    let admin = MockAdmin::for_test();
    let one = s.plan(&admin, 1, "revoke-1", Operation::Revoke).unwrap();
    let two = s.plan(&admin, 1, "revoke-2", Operation::Revoke).unwrap();
    s.apply(&admin, one).unwrap();
    assert!(s.apply(&admin, two).is_err());
}
