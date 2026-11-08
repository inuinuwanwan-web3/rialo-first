#[path = "../examples/support/mock_nv_counter_anchor.rs"]
mod model;
use model::{
    MockNvCounterAnchor as Anchor,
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
static NEXT: AtomicU64 = AtomicU64::new(0);
const NOW: &str = "1970-01-01T00:00:09.000Z";
struct Fixture {
    root: PathBuf,
    data: PathBuf,
    witness: PathBuf,
    audit: PathBuf,
}
impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "rialo-nv-mock-{}-{}",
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
    fn registry(&self) -> Registry {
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
    fn update(&self) {
        self.registry().update(2, 1, NOW).unwrap();
    }
    fn finish(&self, a: &mut Anchor) {
        a.prepare_for_test(&self.registry()).unwrap();
        a.increment_for_test().unwrap();
        a.finish_for_test(&self.registry()).unwrap();
    }
    fn denied_consumer(&self, a: &Anchor) {
        let v = a.run(
            &self.registry(),
            &produce(Scenario::Registered, 1),
            &self.audit,
            "blocked",
            NOW,
            7000,
            "11111111111111111111111111111111",
        );
        assert_eq!(v["consumer_invoked"], false);
        assert_eq!(v["production_use_allowed"], false);
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}
#[test]
fn normal_update() {
    let f = Fixture::new();
    let mut a = Anchor::enroll_for_test(&f.registry()).unwrap();
    f.update();
    f.finish(&mut a);
    assert_eq!(a.counter(), 1);
    assert!(a.check(&f.registry()).is_ok());
}
#[test]
fn counter_rollback_detected() {
    let f = Fixture::new();
    let mut a = Anchor::enroll_for_test(&f.registry()).unwrap();
    f.update();
    f.finish(&mut a);
    a.corrupt_counter_for_attack(0);
    assert_eq!(a.check(&f.registry()), Err("counter_binding_mismatch"));
    f.denied_consumer(&a);
}
#[test]
fn digest_tamper_detected() {
    let f = Fixture::new();
    let mut a = Anchor::enroll_for_test(&f.registry()).unwrap();
    a.corrupt_digest_for_attack();
    assert_eq!(a.check(&f.registry()), Err("history_binding_mismatch"));
    f.denied_consumer(&a);
}
#[test]
fn counter_jump_denied() {
    let f = Fixture::new();
    let mut a = Anchor::enroll_for_test(&f.registry()).unwrap();
    a.corrupt_counter_for_attack(12);
    assert_eq!(a.check(&f.registry()), Err("counter_binding_mismatch"));
}
#[test]
fn prepared_blocks_consumer() {
    let f = Fixture::new();
    let mut a = Anchor::enroll_for_test(&f.registry()).unwrap();
    f.update();
    a.prepare_for_test(&f.registry()).unwrap();
    f.denied_consumer(&a);
    assert_eq!(a.check(&f.registry()), Err("recovery_required"));
}
#[test]
fn incremented_blocks_consumer() {
    let f = Fixture::new();
    let mut a = Anchor::enroll_for_test(&f.registry()).unwrap();
    f.update();
    a.prepare_for_test(&f.registry()).unwrap();
    a.increment_for_test().unwrap();
    f.denied_consumer(&a);
}
#[test]
fn explicit_restart_completion() {
    let f = Fixture::new();
    let mut a = Anchor::enroll_for_test(&f.registry()).unwrap();
    f.update();
    a.prepare_for_test(&f.registry()).unwrap();
    a.increment_for_test().unwrap();
    drop(f.registry());
    let reopened = f.registry();
    assert_eq!(
        a.recover_for_test(&reopened),
        Ok("COMPLETED_FROM_RETAINED_INTENT")
    );
    assert!(a.check(&reopened).is_ok());
}
#[test]
fn explicit_abort_before_increment() {
    let f = Fixture::new();
    let old = f.backup();
    let mut a = Anchor::enroll_for_test(&f.registry()).unwrap();
    f.update();
    a.prepare_for_test(&f.registry()).unwrap();
    f.restore(&old);
    assert_eq!(
        a.recover_for_test(&f.registry()),
        Ok("ABORTED_BEFORE_INCREMENT")
    );
    assert_eq!(a.counter(), 0);
    assert!(a.check(&f.registry()).is_ok());
}
#[test]
fn candidate_without_increment_not_auto_replayed() {
    let f = Fixture::new();
    let mut a = Anchor::enroll_for_test(&f.registry()).unwrap();
    f.update();
    a.prepare_for_test(&f.registry()).unwrap();
    assert_eq!(
        a.recover_for_test(&f.registry()),
        Err("ambiguous_recovery_denied")
    );
    f.denied_consumer(&a);
}
#[test]
fn old_registry_after_increment_not_recovered() {
    let f = Fixture::new();
    let old = f.backup();
    let mut a = Anchor::enroll_for_test(&f.registry()).unwrap();
    f.update();
    a.prepare_for_test(&f.registry()).unwrap();
    a.increment_for_test().unwrap();
    f.restore(&old);
    assert_eq!(
        a.recover_for_test(&f.registry()),
        Err("ambiguous_recovery_denied")
    );
}
#[test]
fn simultaneous_registry_checkpoint_rollback() {
    let f = Fixture::new();
    let old = f.backup();
    let mut a = Anchor::enroll_for_test(&f.registry()).unwrap();
    f.update();
    f.finish(&mut a);
    f.restore(&old);
    assert_eq!(a.check(&f.registry()), Err("history_binding_mismatch"));
    f.denied_consumer(&a);
}
#[test]
fn limitation_entire_anchor_rollback_is_not_protected() {
    let f = Fixture::new();
    let old = f.backup();
    let mut a = Anchor::enroll_for_test(&f.registry()).unwrap();
    let old_anchor = a.clone();
    f.update();
    f.finish(&mut a);
    f.restore(&old);
    assert!(old_anchor.check(&f.registry()).is_ok()); /* LIMITATION, not successful defense */
}
#[test]
fn limitation_reenrollment_is_not_safe_recovery() {
    let f = Fixture::new();
    let old = f.backup();
    let mut a = Anchor::enroll_for_test(&f.registry()).unwrap();
    f.update();
    f.finish(&mut a);
    f.restore(&old);
    assert!(a.check(&f.registry()).is_err());
    let r = f.registry();
    let reenrolled = Anchor::enroll_for_test(&r).unwrap();
    assert!(reenrolled.check(&r).is_ok());
}
#[test]
fn second_increment_refused() {
    let f = Fixture::new();
    let mut a = Anchor::enroll_for_test(&f.registry()).unwrap();
    f.update();
    a.prepare_for_test(&f.registry()).unwrap();
    a.increment_for_test().unwrap();
    assert_eq!(a.increment_for_test(), Err("counter_binding_mismatch"));
}
#[test]
fn finish_before_increment_refused() {
    let f = Fixture::new();
    let mut a = Anchor::enroll_for_test(&f.registry()).unwrap();
    f.update();
    a.prepare_for_test(&f.registry()).unwrap();
    assert_eq!(
        a.finish_for_test(&f.registry()),
        Err("counter_not_advanced")
    );
}
#[test]
fn missing_intent_refused() {
    let f = Fixture::new();
    let mut a = Anchor::enroll_for_test(&f.registry()).unwrap();
    assert_eq!(a.increment_for_test(), Err("no_pending_update"));
    assert_eq!(a.recover_for_test(&f.registry()), Err("no_pending_update"));
}
#[test]
fn duplicate_prepare_refused() {
    let f = Fixture::new();
    let mut a = Anchor::enroll_for_test(&f.registry()).unwrap();
    f.update();
    a.prepare_for_test(&f.registry()).unwrap();
    assert_eq!(a.prepare_for_test(&f.registry()), Err("recovery_required"));
}
#[test]
fn old_candidate_reinsertion_refused() {
    let f = Fixture::new();
    let mut a = Anchor::enroll_for_test(&f.registry()).unwrap();
    assert_eq!(
        a.prepare_for_test(&f.registry()),
        Err("not_single_extension")
    );
}
#[test]
fn registry_corruption_refused() {
    let f = Fixture::new();
    let r = f.registry();
    let a = Anchor::enroll_for_test(&r).unwrap();
    fs::write(f.data.join("registry.json"), b"{").unwrap();
    assert!(a.check(&r).is_err());
    let v = a.run(
        &r,
        &produce(Scenario::Registered, 1),
        &f.audit,
        "bad",
        NOW,
        7000,
        "11111111111111111111111111111111",
    );
    assert_eq!(v["consumer_invoked"], false);
}
#[test]
fn checkpoint_corruption_refused() {
    let f = Fixture::new();
    let r = f.registry();
    let a = Anchor::enroll_for_test(&r).unwrap();
    fs::write(f.witness.join("head.json"), b"{").unwrap();
    assert!(a.check(&r).is_err());
}
#[test]
fn counter_overflow_denied() {
    let f = Fixture::new();
    let mut a = Anchor::enroll_for_test(&f.registry()).unwrap();
    a.exhaust_counter_for_test();
    f.update();
    assert_eq!(a.prepare_for_test(&f.registry()), Err("counter_overflow"));
}
#[test]
fn matched_gate_uses_existing_consumer() {
    let f = Fixture::new();
    let a = Anchor::enroll_for_test(&f.registry()).unwrap();
    let v = a.run(
        &f.registry(),
        &produce(Scenario::Registered, 1),
        &f.audit,
        "ok",
        NOW,
        7000,
        "11111111111111111111111111111111",
    );
    assert_eq!(v["consumer_invoked"], true);
    assert_eq!(v["production_use_allowed"], false);
    assert_eq!(v["independent_production_anchor_verified"], false);
}

fn rewrite_first_time(f: &Fixture) {
    use sha2::{Digest, Sha256};
    let path = f.data.join("registry.json");
    let text = fs::read_to_string(&path).unwrap();
    let text = text.replacen(NOW, "1970-01-01T00:00:08.000Z", 1);
    let v: serde_json::Value = serde_json::from_str(&text).unwrap();
    fs::write(&path, text.as_bytes()).unwrap();
    fs::write(f.witness.join("head.json"),serde_json::to_vec(&serde_json::json!({"generation":v["events"].as_array().unwrap().len(),"sha256":format!("{:x}",Sha256::digest(text.as_bytes()))})).unwrap()).unwrap();
}
#[test]
fn rehashed_history_tamper_rejected() {
    let f = Fixture::new();
    let a = Anchor::enroll_for_test(&f.registry()).unwrap();
    rewrite_first_time(&f);
    assert_eq!(a.check(&f.registry()), Err("history_binding_mismatch"));
}
#[test]
fn forged_extension_rejected() {
    let f = Fixture::new();
    let mut a = Anchor::enroll_for_test(&f.registry()).unwrap();
    f.update();
    rewrite_first_time(&f);
    assert_eq!(
        a.prepare_for_test(&f.registry()),
        Err("history_prefix_mismatch")
    );
}
#[test]
fn retained_intent_rejects_rehashed_candidate() {
    let f = Fixture::new();
    let mut a = Anchor::enroll_for_test(&f.registry()).unwrap();
    f.update();
    a.prepare_for_test(&f.registry()).unwrap();
    a.increment_for_test().unwrap();
    rewrite_first_time(&f);
    assert_eq!(
        a.finish_for_test(&f.registry()),
        Err("pending_history_mismatch")
    );
    assert_eq!(
        a.recover_for_test(&f.registry()),
        Err("ambiguous_recovery_denied")
    );
}
