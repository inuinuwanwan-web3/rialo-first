#[path = "../examples/support/object_provider_fixture.rs"]
mod object;
use fixture::{
    FixtureExchange as Exchange, FixturePrincipal as Principal, FixtureRequest as Request,
    external::{
        ExternalAnchorReader, MockAdmin, MockExternalAnchor as Authority, Operation,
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
    },
    manage_fixture, response_fixture, run_fixture,
};
use object::provider as fixture;
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::PathBuf,
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
};
static NEXT: AtomicU64 = AtomicU64::new(0);
const NOW: &str = "1970-01-01T00:00:09.000Z";
fn req() -> Request<'static> {
    Request {
        request_id: "fixture-read",
        tick: 77,
        deadline_ms: 10000,
    }
}
struct F {
    root: PathBuf,
    tip: String,
    local_pin: String,
}
impl F {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "rialo-provider-fixture-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        ));
        fs::create_dir(&root).unwrap();
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
        for name in ["registry", "checkpoint", "local", "authority", "audit"] {
            let p = root.join(name);
            fs::create_dir(&p).unwrap();
            fs::set_permissions(p, fs::Permissions::from_mode(0o700)).unwrap();
        }
        Registry::initialize(&root.join("registry"), &root.join("checkpoint")).unwrap();
        let r = Registry::open(&root.join("registry"), &root.join("checkpoint")).unwrap();
        r.register(FIXTURE, 0, NOW).unwrap();
        let a = Anchor::enroll_for_test(&r).unwrap();
        let disk = Disk::open(&root.join("local")).unwrap();
        let bytes = disk.candidate(&a, None).unwrap();
        let local_pin = Disk::candidate_pin(&bytes);
        disk.save(&bytes, None, &local_pin, &|_| Ok(())).unwrap();
        let before =
            Authority::initialize_for_test(&root.join("authority"), &MockAdmin::for_test())
                .unwrap();
        let mut authority = Authority::open(&root.join("authority"), &before).unwrap();
        let tip = manage_fixture(
            &mut authority,
            Principal::Administrator,
            0,
            "register",
            Operation::Register { snapshot: bytes },
        )
        .unwrap();
        Self {
            root,
            tip,
            local_pin,
        }
    }
    fn authority(&self) -> Authority {
        Authority::open(&self.root.join("authority"), &self.tip).unwrap()
    }
    fn response(&self) -> Exchange {
        Exchange {
            origin_verified_by_harness: true,
            elapsed_ms: 1,
            body: Some(response_fixture(&self.authority(), &req()).unwrap()),
        }
    }
    fn run(&self, p: Principal, request: &Request, e: &Exchange) -> serde_json::Value {
        execute(&self.root, &self.tip, p, request, e)
    }
    fn reject(&self, e: &Exchange) {
        let v = self.run(Principal::Reader, &req(), e);
        assert_eq!(v["consumer_invoked"], false);
        assert_eq!(v["production_use_allowed"], false);
    }
    fn child(&self, body: &[u8], allow: bool) -> std::process::Output {
        fs::write(self.root.join("response.json"), body).unwrap();
        Command::new(std::env::current_exe().unwrap())
            .args(["--ignored", "--exact", "fixture_child", "--nocapture"])
            .env("RIALO_PROVIDER_FIXTURE", &self.root)
            .env("RIALO_PROVIDER_TIP", &self.tip)
            .env("RIALO_PROVIDER_ALLOW", if allow { "yes" } else { "no" })
            .output()
            .unwrap()
    }
}
impl Drop for F {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}
fn execute(
    root: &std::path::Path,
    tip: &str,
    p: Principal,
    request: &Request,
    e: &Exchange,
) -> serde_json::Value {
    let authority = Authority::open(&root.join("authority"), tip).unwrap();
    let disk = Disk::open(&root.join("local")).unwrap();
    let r = Registry::open(&root.join("registry"), &root.join("checkpoint")).unwrap();
    run_fixture(
        &authority,
        p,
        request,
        e,
        &disk,
        &r,
        &produce(Scenario::Registered, 1),
        &root.join("audit"),
        "read",
        NOW,
        7000,
        "11111111111111111111111111111111",
    )
}
fn edit(e: &mut Exchange, f: impl FnOnce(&mut serde_json::Value)) {
    let mut v: serde_json::Value = serde_json::from_slice(e.body.as_ref().unwrap()).unwrap();
    f(&mut v);
    e.body = Some(serde_json::to_vec(&v).unwrap());
}
use object::{Exchange as ObjectExchange, Fault, ObjectStoreFixture as Store, Witness};
struct H {
    f: F,
    objects: Store,
    version: String,
    witness: Witness,
}
impl H {
    fn new() -> Self {
        let f = F::new();
        let mut objects = Store::new();
        let version = objects
            .put(
                fs::read(f.root.join("local/anchor.json")).unwrap(),
                None,
                "put-1",
                "response-1",
                1,
                1000,
            )
            .unwrap();
        let witness = objects.capture_witness_for_test().unwrap();
        Self {
            f,
            objects,
            version,
            witness,
        }
    }
    fn exchange(&self) -> ObjectExchange {
        ObjectExchange {
            fault: Fault::None,
            origin_verified_by_harness: true,
            elapsed_ms: 1,
            connect_ms: 1,
            read_ms: 1,
            attempts: 1,
            retries: 0,
            redirected: false,
            response_count: 1,
            body: Some(
                self.objects
                    .response(
                        &self.version,
                        req().request_id,
                        "read-response",
                        req().tick,
                        self.f.response().body.unwrap(),
                    )
                    .unwrap(),
            ),
        }
    }
    fn run(&self, e: &ObjectExchange) -> serde_json::Value {
        object::run_object_fixture(
            &self.witness,
            &req(),
            e,
            &self.f.authority(),
            &Disk::open(&self.f.root.join("local")).unwrap(),
            &Registry::open(
                &self.f.root.join("registry"),
                &self.f.root.join("checkpoint"),
            )
            .unwrap(),
            &produce(Scenario::Registered, 1),
            &self.f.root.join("audit"),
            "read",
            NOW,
            7000,
            "11111111111111111111111111111111",
        )
    }
    fn reject(&self, e: &ObjectExchange) {
        let v = self.run(e);
        assert_eq!(v["consumer_invoked"], false);
        assert_eq!(v["production_use_allowed"], false);
    }
    fn next(&mut self) {
        self.version = self
            .objects
            .put(
                fs::read(self.f.root.join("local/anchor.json")).unwrap(),
                Some(&self.version),
                "put-2",
                "response-2",
                2,
                1000,
            )
            .unwrap();
        self.witness = self.objects.capture_witness_for_test().unwrap();
    }
}
fn change(e: &mut ObjectExchange, f: impl FnOnce(&mut serde_json::Value)) {
    let mut v: serde_json::Value = serde_json::from_slice(e.body.as_ref().unwrap()).unwrap();
    f(&mut v);
    e.body = Some(serde_json::to_vec(&v).unwrap());
}
#[test]
fn normal_create_readback_consumer() {
    let h = H::new();
    assert_eq!(h.run(&h.exchange())["consumer_invoked"], true);
}
#[test]
fn conditional_version_update_and_recovery() {
    let mut h = H::new();
    h.next();
    assert_eq!(h.run(&h.exchange())["consumer_invoked"], true);
}
#[test]
fn missing_precondition_cannot_overwrite() {
    let mut h = H::new();
    assert!(h.objects.put(vec![1], None, "bad", "r", 2, 1000).is_err());
}
#[test]
fn stale_precondition_rejected() {
    let mut h = H::new();
    let old = h.version.clone();
    h.next();
    assert!(
        h.objects
            .put(vec![1], Some(&old), "bad", "r", 3, 1000)
            .is_err()
    );
}
#[test]
fn duplicate_write_not_retried() {
    let mut h = H::new();
    assert!(
        h.objects
            .put(vec![1], Some(&h.version), "put-1", "r", 2, 1000)
            .is_err()
    );
}
#[test]
fn correct_digest_old_version_rejected() {
    let mut h = H::new();
    let old = h.version.clone();
    h.next();
    let mut e = h.exchange();
    e.body = Some(
        h.objects
            .response(
                &old,
                req().request_id,
                "r",
                77,
                h.f.response().body.unwrap(),
            )
            .unwrap(),
    );
    h.reject(&e);
}
#[test]
fn forged_version_id_rejected() {
    let h = H::new();
    let mut e = h.exchange();
    change(&mut e, |v| v["version"] = serde_json::json!("forged"));
    h.reject(&e);
}
#[test]
fn new_version_wrong_digest_rejected() {
    let mut h = H::new();
    h.next();
    let mut e = h.exchange();
    change(&mut e, |v| {
        v["body_digest"] = serde_json::json!("0".repeat(64))
    });
    h.reject(&e);
}
#[test]
fn body_tamper_rejected() {
    let h = H::new();
    let mut e = h.exchange();
    change(&mut e, |v| {
        v["inventory"]["versions"][0]["body"] = serde_json::json!([1, 2])
    });
    h.reject(&e);
}
#[test]
fn marker_insertion_rejected() {
    let mut h = H::new();
    h.objects.insert_marker_for_attack(2);
    h.reject(&h.exchange());
}
#[test]
fn marker_deletion_requires_retained_audit_witness() {
    let mut h = H::new();
    let m = h.objects.insert_marker_for_attack(2);
    h.objects.delete_version_for_fixture(&m, 3, true).unwrap();
    h.reject(&h.exchange());
}
#[test]
fn retention_blocks_admin_delete() {
    let mut h = H::new();
    assert_eq!(
        h.objects.delete_version_for_fixture(&h.version, 77, true),
        Err("retention_delete_denied")
    );
    assert_eq!(h.run(&h.exchange())["consumer_invoked"], true);
}
#[test]
fn delete_requires_permission() {
    let mut h = H::new();
    assert_eq!(
        h.objects
            .delete_version_for_fixture(&h.version, 1001, false),
        Err("delete_permission_denied")
    );
}
#[test]
fn retention_expiry_delete_latest_detected() {
    let mut h = H::new();
    let old = h.version.clone();
    h.next();
    let latest = h.version.clone();
    h.objects
        .delete_version_for_fixture(&latest, 1001, true)
        .unwrap();
    let mut e = h.exchange_for_version(&old);
    h.reject(&e);
    e.fault = Fault::Http(404);
    h.reject(&e);
}
impl H {
    fn exchange_for_version(&self, id: &str) -> ObjectExchange {
        let mut e = ObjectExchange {
            fault: Fault::None,
            origin_verified_by_harness: true,
            elapsed_ms: 1,
            connect_ms: 1,
            read_ms: 1,
            attempts: 1,
            retries: 0,
            redirected: false,
            response_count: 1,
            body: None,
        };
        e.body = Some(
            self.objects
                .response(
                    id,
                    req().request_id,
                    "r",
                    77,
                    self.f.response().body.unwrap(),
                )
                .unwrap(),
        );
        e
    }
}
#[test]
fn retention_missing_or_short_rejected() {
    let mut h = H::new();
    let e = h.exchange();
    let mut v: serde_json::Value = serde_json::from_slice(e.body.as_ref().unwrap()).unwrap();
    v["inventory"]["versions"][0]["retain_until"] = serde_json::json!(77);
    let mut changed = h.exchange();
    changed.body = Some(serde_json::to_vec(&v).unwrap());
    h.reject(&changed);
    h.objects
        .delete_version_for_fixture(&h.version, 1001, true)
        .unwrap();
    assert!(h.objects.capture_witness_for_test().is_err());
}
#[test]
fn expired_retention_even_with_matching_witness_denied() {
    let f = F::new();
    let mut objects = Store::new();
    let version = objects
        .put(
            fs::read(f.root.join("local/anchor.json")).unwrap(),
            None,
            "put",
            "r",
            1,
            77,
        )
        .unwrap();
    let witness = objects.capture_witness_for_test().unwrap();
    let h = H {
        f,
        objects,
        version,
        witness,
    };
    h.reject(&h.exchange());
}
#[test]
fn future_created_object_denied() {
    let f = F::new();
    let mut objects = Store::new();
    let version = objects
        .put(
            fs::read(f.root.join("local/anchor.json")).unwrap(),
            None,
            "put",
            "r",
            78,
            1000,
        )
        .unwrap();
    let witness = objects.capture_witness_for_test().unwrap();
    let h = H {
        f,
        objects,
        version,
        witness,
    };
    h.reject(&h.exchange());
}
#[test]
fn old_provider_response_with_retained_new_witness_denied() {
    let mut h = H::new();
    let old = h.exchange();
    h.next();
    h.reject(&old);
}
#[test]
fn audit_evidence_removal_denied() {
    let h = H::new();
    let mut e = h.exchange();
    change(&mut e, |v| v["inventory"]["audit"] = serde_json::json!([]));
    h.reject(&e);
}
#[test]
fn provider_request_id_mismatch_denied() {
    let h = H::new();
    let mut e = h.exchange();
    change(&mut e, |v| v["request_id"] = serde_json::json!("old"));
    h.reject(&e);
}
#[test]
fn empty_response_id_denied() {
    let h = H::new();
    let mut e = h.exchange();
    change(&mut e, |v| v["response_id"] = serde_json::json!(""));
    h.reject(&e);
}
#[test]
fn stale_timestamp_denied() {
    let h = H::new();
    let mut e = h.exchange();
    change(&mut e, |v| v["response_tick"] = serde_json::json!(76));
    h.reject(&e);
}
#[test]
fn malformed_response_denied() {
    let h = H::new();
    let mut e = h.exchange();
    e.body = Some(b"{".to_vec());
    h.reject(&e);
}
#[test]
fn empty_response_denied() {
    let h = H::new();
    let mut e = h.exchange();
    e.body = Some(vec![]);
    h.reject(&e);
}
#[test]
fn absent_response_denied() {
    let h = H::new();
    let mut e = h.exchange();
    e.body = None;
    h.reject(&e);
}
#[test]
fn duplicate_response_denied() {
    let h = H::new();
    let mut e = h.exchange();
    e.response_count = 2;
    h.reject(&e);
}
#[test]
fn retry_denied() {
    let h = H::new();
    let mut e = h.exchange();
    e.retries = 1;
    h.reject(&e);
}
#[test]
fn redirect_denied() {
    let h = H::new();
    let mut e = h.exchange();
    e.redirected = true;
    h.reject(&e);
}
#[test]
fn request_budget_exceeded_denied() {
    let h = H::new();
    let mut e = h.exchange();
    e.attempts = 5;
    h.reject(&e);
}
#[test]
fn connection_deadline_denied() {
    let h = H::new();
    let mut e = h.exchange();
    e.connect_ms = 3001;
    h.reject(&e);
}
#[test]
fn read_deadline_denied() {
    let h = H::new();
    let mut e = h.exchange();
    e.read_ms = 3001;
    h.reject(&e);
}
#[test]
fn overall_deadline_denied() {
    let h = H::new();
    let mut e = h.exchange();
    e.elapsed_ms = 10001;
    h.reject(&e);
}
#[test]
fn unknown_origin_denied() {
    let h = H::new();
    let mut e = h.exchange();
    e.origin_verified_by_harness = false;
    h.reject(&e);
}
#[test]
fn partial_success_does_not_admit_or_retry() {
    let h = H::new();
    let mut e = h.exchange();
    e.fault = Fault::PartialSuccess;
    h.reject(&e);
}
macro_rules! fault_case {
    ($name:ident,$fault:expr) => {
        #[test]
        fn $name() {
            let h = H::new();
            let mut e = h.exchange();
            e.fault = $fault;
            h.reject(&e);
        }
    };
}
fault_case!(timeout_denied, Fault::Timeout);
fault_case!(reset_denied, Fault::Reset);
fault_case!(dns_denied, Fault::Dns);
fault_case!(http_401_denied, Fault::Http(401));
fault_case!(http_403_denied, Fault::Http(403));
fault_case!(http_404_denied, Fault::Http(404));
fault_case!(http_409_denied, Fault::Http(409));
fault_case!(http_429_denied, Fault::Http(429));
fault_case!(http_500_denied, Fault::Http(500));
fault_case!(http_503_denied, Fault::Http(503));
#[test]
fn limitation_store_and_witness_rollback_not_protected() {
    let mut h = H::new();
    let old_store = h.objects.clone();
    let old_witness = h.witness.clone();
    let old_version = h.version.clone();
    h.next();
    h.objects = old_store;
    h.witness = old_witness;
    h.version = old_version;
    assert_eq!(h.run(&h.exchange())["consumer_invoked"], true); /* NOT PROTECTED: witness rolled back too */
}
