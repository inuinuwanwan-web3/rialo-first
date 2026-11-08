//! Offline fixture coordinator. Durable stage audit; no auto replay of uncertain work.
#[allow(dead_code)]
#[path = "../../src/offline_reports/mod.rs"]
mod reports;
#[path = "safe_observation_save.rs"]
mod saving;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    fs::{self, File, OpenOptions},
    io::Write,
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::{Path, PathBuf},
    time::SystemTime,
};
const CAP: usize = 128;
const AUDIT: &str = "audit.json";
const PENDING: &str = ".audit.pending";
type R<T> = Result<T, &'static str>;
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    seq: u64,
    run_id: String,
    requested_run_id: String,
    expected_network: Option<String>,
    expected_target: Option<String>,
    run_time_utc: String,
    saved_at_utc: Option<String>,
    consumer_started_at_utc: Option<String>,
    evaluated_at_utc: Option<String>,
    input_sha256: Option<String>,
    network: Option<String>,
    target: Option<String>,
    policy_id: String,
    producer_id: String,
    acquisition_method: String,
    acquisition_completed_at_utc: Option<String>,
    source_authentication: String,
    mock_authentication: Option<String>,
    mock_source_id: Option<String>,
    mock_policy_revision: Option<u64>,
    phase: String,
    validation: String,
    save: String,
    consumer: String,
    reason: String,
}
#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Ledger {
    version: u32,
    records: Vec<Record>,
}
struct Session {
    dir: File,
    lock: File,
    path: PathBuf,
    ledger: Ledger,
}
fn digest(b: &[u8]) -> String {
    format!("{:x}", Sha256::digest(b))
}
fn run_id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}
fn load(dir: &File) -> R<Ledger> {
    let Some(b) = saving::read(dir, AUDIT)? else {
        return Ok(Ledger {
            version: 1,
            records: vec![],
        });
    };
    let envelope: Value = serde_json::from_slice(&b).map_err(|_| "audit_invalid")?;
    let payload = envelope.get("payload").ok_or("audit_invalid")?;
    if envelope["sha256"] != digest(&serde_json::to_vec(payload).map_err(|_| "audit_invalid")?) {
        return Err("audit_checksum_mismatch");
    }
    let l: Ledger = serde_json::from_value(payload.clone()).map_err(|_| "audit_invalid")?;
    if l.version != 1 || l.records.len() > CAP {
        return Err("audit_invalid");
    }
    let mut ids = BTreeSet::new();
    for (i, r) in l.records.iter().enumerate() {
        if r.seq != i as u64 + 1
            || !run_id(&r.run_id)
            || !ids.insert(&r.run_id)
            || !reports::timestamp(&r.run_time_utc)
            || r.source_authentication != "UNVERIFIED"
            || r.mock_authentication
                .as_ref()
                .is_some_and(|a| !["MOCK_PASSED", "MOCK_FAILED"].contains(&a.as_str()))
            || ![
                "intent",
                "validated",
                "save_started",
                "saved",
                "consumer_started",
                "complete",
                "rejected",
                "duplicate",
                "blocked",
            ]
            .contains(&r.phase.as_str())
            || r.input_sha256
                .as_ref()
                .is_some_and(|s| s.len() != 64 || !s.bytes().all(|b| b.is_ascii_hexdigit()))
        {
            return Err("audit_invalid");
        }
        if r.phase == "complete"
            && (r.validation != "passed"
                || r.save != "committed"
                || !["succeeded", "failed"].contains(&r.consumer.as_str()))
        {
            return Err("audit_invalid");
        }
    }
    Ok(l)
}
fn open(path: &Path) -> R<Session> {
    let dir = saving::directory(path)?;
    for e in fs::read_dir(saving::at(&dir, "")).map_err(|_| "store_read_failed")? {
        let name = e.map_err(|_| "store_read_failed")?.file_name();
        if ![AUDIT, PENDING, ".observation.lock", "data"]
            .iter()
            .any(|n| name == *n)
        {
            return Err("dedicated_audit_store_required");
        }
    }
    let lock = OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .mode(0o600)
        .custom_flags(0x20000 | 0x800)
        .open(saving::at(&dir, ".observation.lock"))
        .map_err(|_| "audit_lock_failed")?;
    saving::private_file(&lock)?;
    lock.try_lock().map_err(|_| "audit_busy")?;
    saving::unchanged(&dir, path, &lock)?;
    let ledger = load(&dir)?;
    let data_path = path.join("data");
    if data_path.exists() {
        let data_dir = saving::directory(&data_path)?;
        if let Some(b) = saving::read(&data_dir, "observation.json")? {
            let hash = digest(&b);
            if !ledger.records.iter().any(|r| {
                r.input_sha256.as_deref() == Some(hash.as_str())
                    && r.validation == "passed"
                    && r.save != "not_started"
            }) {
                return Err("audit_data_mismatch");
            }
        }
    }
    Ok(Session {
        dir,
        lock,
        path: path.to_owned(),
        ledger,
    })
}
fn terminal(r: &Record) -> bool {
    ["complete", "rejected", "duplicate", "blocked"].contains(&r.phase.as_str())
}
impl Session {
    fn pending(&self) -> bool {
        fs::symlink_metadata(saving::at(&self.dir, PENDING)).is_ok()
    }
    fn persist(&self, hook: &impl Fn(&str) -> R<()>) -> R<()> {
        saving::unchanged(&self.dir, &self.path, &self.lock)?;
        let payload = serde_json::to_value(&self.ledger).map_err(|_| "audit_serialize_failed")?;
        let bytes=serde_json::to_vec(&json!({"sha256":digest(&serde_json::to_vec(&payload).map_err(|_|"audit_serialize_failed")?),"payload":payload})).map_err(|_|"audit_serialize_failed")?;
        if bytes.len() > 1048576 {
            return Err("audit_size_limit");
        }
        let phase = self
            .ledger
            .records
            .last()
            .map(|r| r.phase.as_str())
            .unwrap_or("none");
        let mut f = OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .custom_flags(0x20000)
            .open(saving::at(&self.dir, PENDING))
            .map_err(|_| "audit_stage_failed")?;
        f.write_all(&bytes[..bytes.len() / 2])
            .map_err(|_| "audit_write_failed")?;
        hook(&format!("audit_partial:{phase}"))?;
        f.write_all(&bytes[bytes.len() / 2..])
            .map_err(|_| "audit_write_failed")?;
        f.sync_all().map_err(|_| "audit_sync_failed")?;
        drop(f);
        if saving::read(&self.dir, PENDING)?.as_deref() != Some(bytes.as_slice()) {
            return Err("audit_stage_invalid");
        }
        saving::unchanged(&self.dir, &self.path, &self.lock)?;
        fs::rename(saving::at(&self.dir, PENDING), saving::at(&self.dir, AUDIT))
            .map_err(|_| "audit_commit_failed")?;
        self.dir
            .sync_all()
            .map_err(|_| "audit_durability_unknown")?;
        hook(&format!("audit_committed:{phase}"))?;
        Ok(())
    }
    fn phase(&mut self, phase: &str, hook: &impl Fn(&str) -> R<()>) -> R<()> {
        self.ledger
            .records
            .last_mut()
            .ok_or("audit_missing_run")?
            .phase = phase.into();
        self.persist(hook)
    }
}
fn output(status: &str, reason: &str, consumer: bool) -> Value {
    json!({"audit_wrapper_version":"1.0","status":status,"reason":reason,"consumer_invoked":consumer,"source_authentication":"UNVERIFIED","production_use_allowed":false,"action_authorized":false})
}
pub struct MockAdmission {
    pub source_id: &'static str,
    pub revision: u64,
    pub rejection: Option<&'static str>,
}
pub fn run(
    bytes: &[u8],
    store: &Path,
    id: &str,
    now: &str,
    max: u64,
    target: &str,
    policy: &str,
) -> Value {
    run_with_hook(bytes, store, id, now, max, target, policy, &|_| Ok(()))
}
pub fn run_with_hook(
    bytes: &[u8],
    store: &Path,
    id: &str,
    now: &str,
    max: u64,
    target: &str,
    policy: &str,
    hook: &impl Fn(&str) -> R<()>,
) -> Value {
    run_common(bytes, store, id, now, max, target, policy, None, hook)
}
pub fn run_mock_with_hook(
    bytes: &[u8],
    store: &Path,
    id: &str,
    now: &str,
    max: u64,
    target: &str,
    policy: &str,
    admission: MockAdmission,
    hook: &impl Fn(&str) -> R<()>,
) -> Value {
    run_common(
        bytes,
        store,
        id,
        now,
        max,
        target,
        policy,
        Some(admission),
        hook,
    )
}
fn run_common(
    bytes: &[u8],
    store: &Path,
    id: &str,
    now: &str,
    max: u64,
    target: &str,
    policy: &str,
    mock: Option<MockAdmission>,
    hook: &impl Fn(&str) -> R<()>,
) -> Value {
    let mut invoked = false;
    match execute(
        bytes,
        store,
        id,
        now,
        max,
        target,
        policy,
        mock,
        hook,
        &mut invoked,
    ) {
        Ok(v) => v,
        Err(e) => output("rejected", e, invoked),
    }
}

fn execute(
    bytes: &[u8],
    store: &Path,
    id: &str,
    now: &str,
    max: u64,
    target: &str,
    policy: &str,
    mock: Option<MockAdmission>,
    hook: &impl Fn(&str) -> R<()>,
    invoked: &mut bool,
) -> R<Value> {
    if !run_id(id) || id.starts_with("sys-") {
        return Err("invalid_run_id");
    }
    let mut s = open(store)?;
    if s.pending() {
        return Err("audit_pending_recovery_required");
    }
    let reused_reason = s
        .ledger
        .records
        .iter()
        .find(|r| r.requested_run_id == id)
        .map(|old| {
            if terminal(old) {
                "run_id_already_recorded"
            } else {
                "run_id_incomplete_recovery_required"
            }
        });
    if s.ledger.records.len() >= CAP {
        return Err("audit_capacity_reached");
    }
    let hash = if bytes.len() <= 1048577 {
        Some(digest(bytes))
    } else {
        None
    };
    let blocking = s.ledger.records.iter().any(|r| !terminal(r));
    let duplicate = s
        .ledger
        .records
        .iter()
        .any(|r| r.input_sha256 == hash && r.validation == "passed" && r.save != "not_started");
    let backward = reports::timestamp(now)
        && s.ledger
            .records
            .iter()
            .filter_map(|r| r.evaluated_at_utc.as_deref())
            .any(|old| old > now);
    let t = rialo_first::readonly_report::utc_timestamp(SystemTime::now())
        .map_err(|_| "audit_clock_failed")?;
    s.ledger.records.push(Record {
        seq: s.ledger.records.len() as u64 + 1,
        run_id: if reused_reason.is_some() {
            format!("sys-denied-{}", s.ledger.records.len() + 1)
        } else {
            id.into()
        },
        requested_run_id: id.into(),
        expected_network: saving::wrapper::policy_for(policy)
            .and_then(|p| p["network"].as_str().map(str::to_owned)),
        expected_target: <rialo_cdk::rpc::types::Pubkey as std::str::FromStr>::from_str(target)
            .ok()
            .map(|p| p.to_string()),
        run_time_utc: t,
        saved_at_utc: None,
        consumer_started_at_utc: None,
        evaluated_at_utc: reports::timestamp(now).then(|| now.into()),
        input_sha256: hash,
        network: None,
        target: None,
        policy_id: if ["synthetic-v1", "synthetic-v2"].contains(&policy) {
            policy.into()
        } else {
            "UNKNOWN".into()
        },
        producer_id: "UNVERIFIED".into(),
        acquisition_method: "UNKNOWN".into(),
        acquisition_completed_at_utc: None,
        source_authentication: "UNVERIFIED".into(),
        mock_authentication: mock.as_ref().map(|m| {
            if m.rejection.is_some() {
                "MOCK_FAILED"
            } else {
                "MOCK_PASSED"
            }
            .into()
        }),
        mock_source_id: mock.as_ref().map(|m| {
            if run_id(m.source_id) {
                m.source_id
            } else {
                "UNKNOWN"
            }
            .into()
        }),
        mock_policy_revision: mock.as_ref().map(|m| m.revision),
        phase: "intent".into(),
        validation: "pending".into(),
        save: "not_started".into(),
        consumer: "not_started".into(),
        reason: "validation_pending".into(),
    });
    s.persist(hook)?;
    if let Some(reason) = reused_reason {
        let r = s.ledger.records.last_mut().unwrap();
        r.validation = "rejected".into();
        r.reason = reason.into();
        s.phase("rejected", hook)?;
        let mut out = output("duplicate_id", reason, false);
        out["audit_record"] =
            serde_json::to_value(s.ledger.records.last().unwrap()).map_err(|_| "audit_invalid")?;
        return Ok(out);
    }
    if let Some(raw) = mock.as_ref().and_then(|m| m.rejection) {
        let reason = if [
            "mock_source_unregistered",
            "mock_source_revoked",
            "mock_authentication_failed",
            "mock_authentication_unknown",
            "mock_policy_expired",
            "mock_policy_not_yet_valid",
            "mock_policy_revision_mismatch",
            "mock_payload_binding_mismatch",
            "mock_metadata_binding_mismatch",
            "mock_invalid_evaluation_time",
            "verifier_source_unregistered",
            "verifier_freshness_denied",
            "verifier_data_validation_failed",
            "anchor_unavailable",
            "anchor_stale_state",
            "anchor_history_mismatch",
            "anchor_not_current",
            "anchor_registry_invalid",
            "invalid_json",
        ]
        .contains(&raw)
        {
            raw
        } else {
            "mock_authentication_rejected"
        };
        let r = s.ledger.records.last_mut().unwrap();
        r.validation = "rejected".into();
        r.reason = reason.into();
        s.phase("rejected", hook)?;
        let mut out = output("rejected", reason, false);
        out["audit_record"] =
            serde_json::to_value(s.ledger.records.last().unwrap()).map_err(|_| "audit_invalid")?;
        return Ok(out);
    }
    if blocking || duplicate || backward {
        let reason = if blocking {
            "incomplete_previous_run"
        } else if backward {
            "clock_regression"
        } else {
            "input_already_attempted"
        };
        s.ledger.records.last_mut().unwrap().reason = reason.into();
        s.phase(
            if duplicate && !backward && !blocking {
                "duplicate"
            } else {
                "blocked"
            },
            hook,
        )?;
        return Ok(output("rejected", reason, false));
    }
    let checked = match saving::wrapper::validate_fixture(bytes, now, max, target, policy) {
        Ok(v) => v,
        Err(v) => {
            let r = s.ledger.records.last_mut().unwrap();
            r.validation = "rejected".into();
            r.reason = v["reason"].as_str().unwrap_or("validation_failed").into();
            if let Some(reason) = v["gate"]["reason"].as_str() {
                r.reason = reason.into();
            }
            s.phase("rejected", hook)?;
            let mut out = output("rejected", &s.ledger.records.last().unwrap().reason, false);
            out["validation"] = v;
            return Ok(out);
        }
    };
    {
        let r = s.ledger.records.last_mut().unwrap();
        r.validation = "passed".into();
        r.network = checked.policy["network"].as_str().map(str::to_owned);
        r.target = Some(target.into());
        r.producer_id = checked.policy["producer_id"].as_str().unwrap().into();
        r.acquisition_method = "getAccountInfo".into();
        r.acquisition_completed_at_utc =
            checked.gate["latest_observation"]["observation_completed_at_utc"]
                .as_str()
                .map(str::to_owned);
        r.reason = "validated_fixture_only".into();
    }
    s.phase("validated", hook)?;
    let data = store.join("data");
    if !saving::at(&s.dir, "data").exists() {
        fs::DirBuilder::new()
            .mode(0o700)
            .create(saving::at(&s.dir, "data"))
            .map_err(|_| "data_directory_failed")?;
        s.dir.sync_all().map_err(|_| "directory_sync_failed")?;
    }
    saving::directory(&data)?;
    {
        let r = s.ledger.records.last_mut().unwrap();
        r.save = "pending".into();
        r.reason = "publication_pending".into();
    }
    s.phase("save_started", hook)?;
    let saved = match saving::publish_observed(
        bytes,
        &data.join("observation.json"),
        now,
        target,
        &checked.digest,
        saving::Fault::None,
        hook,
    ) {
        Ok(v) => v,
        Err(e) => {
            let r = s.ledger.records.last_mut().unwrap();
            r.save = "unknown".into();
            r.reason = e.into();
            s.persist(hook)?;
            return Err(e);
        }
    };
    if saved.is_none() {
        let r = s.ledger.records.last_mut().unwrap();
        r.save = "duplicate".into();
        r.reason = "committed_duplicate_no_replay".into();
        s.phase("duplicate", hook)?;
        return Ok(output("duplicate", "committed_duplicate_no_replay", false));
    }
    {
        let r = s.ledger.records.last_mut().unwrap();
        r.save = "committed".into();
        r.saved_at_utc = Some(
            rialo_first::readonly_report::utc_timestamp(SystemTime::now())
                .map_err(|_| "audit_clock_failed")?,
        );
        r.reason = "published_and_synced".into();
    }
    s.phase("saved", hook)?;
    {
        let r = s.ledger.records.last_mut().unwrap();
        r.consumer = "attempt_started".into();
        r.consumer_started_at_utc = Some(
            rialo_first::readonly_report::utc_timestamp(SystemTime::now())
                .map_err(|_| "audit_clock_failed")?,
        );
        r.reason = "consumer_outcome_not_yet_known".into();
    }
    s.phase("consumer_started", hook)?;
    hook("before_consumer")?;
    *invoked = true;
    let analysis = saving::wrapper::process(saved.as_deref().unwrap(), now, max, target, policy);
    hook("after_consumer")?;
    {
        let r = s.ledger.records.last_mut().unwrap();
        r.consumer = if analysis["status"] == "analyzed" {
            "succeeded"
        } else {
            "failed"
        }
        .into();
        r.reason = if analysis["status"] == "analyzed" {
            "analysis_and_audit_complete"
        } else {
            "consumer_failed_no_retry"
        }
        .into();
    }
    s.phase("complete", hook)?;
    let mut out = output(
        if analysis["status"] == "analyzed" {
            "complete"
        } else {
            "rejected"
        },
        &s.ledger.records.last().unwrap().reason,
        true,
    );
    out["run_id"] = json!(id);
    out["audit_record"] = serde_json::to_value(s.ledger.records.last().unwrap())
        .map_err(|_| "audit_serialize_failed")?;
    out["result"] = analysis;
    Ok(out)
}
pub fn inspect(store: &Path, now: &str, max: u64) -> Value {
    if max == 0 || !reports::timestamp(now) {
        return output("recovery_required", "invalid_health_policy", false);
    }
    match inspect_inner(store, now, max) {
        Ok(v) => v,
        Err(e) => {
            let mut out = output("recovery_required", e, false);
            out["health"] = json!({"freshness":"unknown","update_status":"unknown"});
            out
        }
    }
}
fn inspect_inner(store: &Path, now: &str, max: u64) -> R<Value> {
    let s = open(store)?;
    let pending = s.pending();
    let mut records = serde_json::to_value(&s.ledger.records).map_err(|_| "audit_invalid")?;
    let path = store.join("data");
    let mut observation = None;
    let mut data_pending = false;
    if path.exists() {
        let dir = saving::directory(&path)?;
        observation = saving::read(&dir, "observation.json")?;
        data_pending = fs::symlink_metadata(saving::at(&dir, ".observation.pending")).is_ok();
    }
    for (r, v) in s.ledger.records.iter().zip(records.as_array_mut().unwrap()) {
        if !terminal(r) {
            v["recovery_status"] = json!("incomplete_no_automatic_retry");
            v["consumer_outcome"] = json!(if r.consumer == "attempt_started" {
                "UNKNOWN"
            } else {
                "not_started"
            });
            v["save_observed"] = json!(if r.save == "committed" {
                "committed"
            } else if data_pending {
                "incomplete_staging"
            } else if observation
                .as_ref()
                .is_some_and(|b| Some(digest(b)) == r.input_sha256)
            {
                "published_durability_unconfirmed"
            } else {
                "not_confirmed"
            });
        }
    }
    let mut health = json!({"freshness":"unknown","update_status":"unknown","reason":"no_committed_observation"});
    if let Some(b) = observation {
        let id = ["synthetic-v1", "synthetic-v2"]
            .into_iter()
            .find(|id| saving::wrapper::policy_for(id).is_some_and(|p| p["sha256"] == digest(&b)));
        if let Some(id) = id {
            let p = saving::wrapper::policy_for(id).unwrap();
            let target = p["target"].as_str().unwrap();
            match saving::wrapper::validate_fixture(&b, now, max, target, id) {
                Ok(v) => {
                    health = json!({"freshness":"fresh","update_status":"within_explicit_age_limit","evidence":v.gate})
                }
                Err(v) => {
                    let stale = v["gate"]["freshness"] == "stale";
                    health = json!({"freshness":if stale{"stale"}else{"unknown"},"update_status":if stale{"overdue"}else{"unknown"},"evidence":v});
                }
            }
        } else {
            health = json!({"freshness":"unknown","update_status":"unknown","reason":"unrecognized_committed_data"});
        }
    }
    let incomplete = pending || s.ledger.records.iter().any(|r| !terminal(r));
    Ok(
        json!({"status":if incomplete{"recovery_required"}else{"inspected"},"audit_pending":pending,"data_pending":data_pending,"records":records,"health":health,"source_authentication":"UNVERIFIED","production_use_allowed":false,"automatic_replay":false,"consumer_invoked":false,"action_authorized":false,"audit_authentication":"UNVERIFIED"}),
    )
}
