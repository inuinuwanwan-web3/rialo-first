#[path = "../examples/support/anchor_provider_fixture.rs"]
mod fixture;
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
#[test]
#[ignore = "Internal offline fixture child; explicitly invoked by parent tests"]
fn fixture_child() {
    let root = PathBuf::from(std::env::var("RIALO_PROVIDER_FIXTURE").unwrap());
    let tip = std::env::var("RIALO_PROVIDER_TIP").unwrap();
    let allow = std::env::var("RIALO_PROVIDER_ALLOW").unwrap() == "yes";
    let e = Exchange {
        origin_verified_by_harness: true,
        elapsed_ms: 1,
        body: Some(fs::read(root.join("response.json")).unwrap()),
    };
    let v = execute(&root, &tip, Principal::Reader, &req(), &e);
    assert_eq!(v["consumer_invoked"], allow);
    assert_eq!(v["production_use_allowed"], false);
}
#[test]
fn normal_registration_evidence_and_consumer() {
    let f = F::new();
    let v = f.run(Principal::Reader, &req(), &f.response());
    assert_eq!(v["consumer_invoked"], true);
    assert_eq!(v["real_provider_authentication"], "UNVERIFIED");
}
#[test]
fn normal_update_authorized_writer() {
    let mut f = F::new();
    let r = Registry::open(&f.root.join("registry"), &f.root.join("checkpoint")).unwrap();
    let disk = Disk::open(&f.root.join("local")).unwrap();
    let mut a = disk.load(&f.local_pin).unwrap();
    r.update(2, 1, NOW).unwrap();
    a.prepare_for_test(&r).unwrap();
    let bytes = disk.candidate(&a, Some(&f.local_pin)).unwrap();
    let next = Disk::candidate_pin(&bytes);
    let mut s = f.authority();
    f.tip = manage_fixture(
        &mut s,
        Principal::Writer,
        1,
        "prepare",
        Operation::Prepare {
            snapshot: bytes.clone(),
        },
    )
    .unwrap();
    disk.save(&bytes, Some(&f.local_pin), &next, &|_| Ok(()))
        .unwrap();
    f.tip = manage_fixture(
        &mut s,
        Principal::Writer,
        2,
        "commit",
        Operation::Commit {
            update_id: "prepare".into(),
        },
    )
    .unwrap();
    assert_eq!(s.expected_digest("fixture-anchor"), Ok(next));
}
#[test]
fn normal_revocation() {
    let mut f = F::new();
    let e = f.response();
    let mut s = f.authority();
    f.tip = manage_fixture(
        &mut s,
        Principal::Administrator,
        1,
        "revoke",
        Operation::Revoke,
    )
    .unwrap();
    drop(s);
    f.reject(&e);
}
#[test]
fn reader_cannot_update() {
    let f = F::new();
    let mut s = f.authority();
    assert!(
        manage_fixture(
            &mut s,
            Principal::Reader,
            1,
            "write",
            Operation::Abort {
                update_id: "x".into()
            }
        )
        .is_err()
    );
    assert_eq!(s.revision(), Ok(1));
}
#[test]
fn writer_cannot_revoke() {
    let f = F::new();
    let mut s = f.authority();
    assert!(manage_fixture(&mut s, Principal::Writer, 1, "revoke", Operation::Revoke).is_err());
}
#[test]
fn writer_cannot_register() {
    let f = F::new();
    let mut s = f.authority();
    assert!(
        manage_fixture(
            &mut s,
            Principal::Writer,
            1,
            "register",
            Operation::Register { snapshot: vec![] }
        )
        .is_err()
    );
}
#[test]
fn impostor_admin_denied() {
    let f = F::new();
    let mut s = f.authority();
    assert!(manage_fixture(&mut s, Principal::Impostor, 1, "revoke", Operation::Revoke).is_err());
}
#[test]
fn unauthenticated_denied() {
    let f = F::new();
    let v = f.run(Principal::Unauthenticated, &req(), &f.response());
    assert_eq!(v["consumer_invoked"], false);
}
#[test]
fn provider_no_response_denied() {
    let f = F::new();
    let mut e = f.response();
    e.body = None;
    f.reject(&e);
}
#[test]
fn provider_delay_denied() {
    let f = F::new();
    let mut e = f.response();
    e.elapsed_ms = 10001;
    f.reject(&e);
}
#[test]
fn deadline_boundary_accepted() {
    let f = F::new();
    let mut e = f.response();
    e.elapsed_ms = 10000;
    assert_eq!(
        f.run(Principal::Reader, &req(), &e)["consumer_invoked"],
        true
    );
}
#[test]
fn transport_origin_unknown_denied() {
    let f = F::new();
    let mut e = f.response();
    e.origin_verified_by_harness = false;
    f.reject(&e);
}
#[test]
fn revision_tamper_denied() {
    let f = F::new();
    let mut e = f.response();
    edit(&mut e, |v| v["revision"] = serde_json::json!(0));
    f.reject(&e);
}
#[test]
fn digest_tamper_denied() {
    let f = F::new();
    let mut e = f.response();
    edit(&mut e, |v| {
        v["expected_digest"] = serde_json::json!("0".repeat(64))
    });
    f.reject(&e);
}
#[test]
fn malformed_response_denied() {
    let f = F::new();
    let mut e = f.response();
    e.body = Some(b"{".to_vec());
    f.reject(&e);
}
#[test]
fn missing_audit_denied() {
    let f = F::new();
    let mut e = f.response();
    edit(&mut e, |v| {
        v.as_object_mut().unwrap().remove("audit");
    });
    f.reject(&e);
}
#[test]
fn changed_audit_denied() {
    let f = F::new();
    let mut e = f.response();
    edit(&mut e, |v| {
        v["audit"]["history_digest"] = serde_json::json!("x")
    });
    f.reject(&e);
}
#[test]
fn wrong_request_denied() {
    let f = F::new();
    let mut e = f.response();
    edit(&mut e, |v| v["request_id"] = serde_json::json!("old"));
    f.reject(&e);
}
#[test]
fn old_request_tick_denied() {
    let f = F::new();
    let mut e = f.response();
    edit(&mut e, |v| v["request_tick"] = serde_json::json!(1));
    f.reject(&e);
}
#[test]
fn wrong_provider_denied() {
    let f = F::new();
    let mut e = f.response();
    edit(&mut e, |v| v["provider"] = serde_json::json!("unknown"));
    f.reject(&e);
}
#[test]
fn wrong_namespace_denied() {
    let f = F::new();
    let mut e = f.response();
    edit(&mut e, |v| v["namespace"] = serde_json::json!("other"));
    f.reject(&e);
}
#[test]
fn production_flag_denied() {
    let f = F::new();
    let mut e = f.response();
    edit(&mut e, |v| {
        v["production_use_allowed"] = serde_json::json!(true)
    });
    f.reject(&e);
}
#[test]
fn oversized_response_denied() {
    let f = F::new();
    let mut e = f.response();
    e.body = Some(vec![b' '; 1048577]);
    f.reject(&e);
}
#[test]
fn duplicate_field_denied() {
    let f = F::new();
    let mut e = f.response();
    let text =
        String::from_utf8(e.body.take().unwrap())
            .unwrap()
            .replacen('{', "{\"schema\":1,", 1);
    e.body = Some(text.into_bytes());
    f.reject(&e);
}
#[test]
fn cached_permit_not_reused_after_revoke() {
    let mut f = F::new();
    let e = f.response();
    let mut s = f.authority();
    f.tip = manage_fixture(
        &mut s,
        Principal::Administrator,
        1,
        "revoke",
        Operation::Revoke,
    )
    .unwrap();
    drop(s);
    assert!(f.child(e.body.as_ref().unwrap(), false).status.success());
}
#[test]
fn restart_child_accepts_verified_fixture() {
    let f = F::new();
    assert!(
        f.child(f.response().body.as_ref().unwrap(), true)
            .status
            .success()
    );
}
#[test]
fn child_rejects_missing_audit() {
    let f = F::new();
    let mut e = f.response();
    edit(&mut e, |v| {
        v.as_object_mut().unwrap().remove("audit");
    });
    assert!(f.child(e.body.as_ref().unwrap(), false).status.success());
}
#[test]
fn fixture_deadline_must_be_explicit() {
    let f = F::new();
    let mut r = req();
    r.deadline_ms = 0;
    f.reject_with_request(&r);
}
impl F {
    fn reject_with_request(&self, r: &Request) {
        assert_eq!(
            self.run(Principal::Reader, r, &self.response())["consumer_invoked"],
            false
        );
    }
}
