//! Offline fixture-policy wrapper. Never acquires data, launches commands or authenticates production sources.
#[allow(dead_code)]
#[path = "../../src/offline_reports/mod.rs"]
mod analysis;
#[path = "agent_observation_gate.rs"]
mod gate;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};
pub const LIMIT: usize = 1048576;
static NEXT: AtomicU64 = AtomicU64::new(0);
pub fn policy() -> Value {
    serde_json::from_str(include_str!(
        "../../tests/fixtures/trusted_sources/synthetic-v1.json"
    ))
    .expect("compiled policy fixture")
}
pub fn read_input(path: &Path) -> Result<Vec<u8>, &'static str> {
    if path.extension().and_then(|s| s.to_str()) != Some("json") {
        return Err("disallowed_input_path");
    }
    for a in path.ancestors().filter(|p| !p.as_os_str().is_empty()) {
        let s = a
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_lowercase();
        if [
            "wallet",
            "secret",
            "credential",
            "token",
            "keypair",
            ".aws",
            ".ssh",
            ".env",
        ]
        .iter()
        .any(|x| s.contains(x))
        {
            return Err("disallowed_input_path");
        }
        if fs::symlink_metadata(a)
            .map_err(|_| "read_failed")?
            .file_type()
            .is_symlink()
        {
            return Err("regular_file_required");
        }
    }
    let before = fs::symlink_metadata(path).map_err(|_| "read_failed")?;
    if !before.is_file() {
        return Err("regular_file_required");
    }
    // Linux O_NOFOLLOW|O_NONBLOCK: refuse symlink/FIFO substitution at final open.
    #[cfg(not(target_os = "linux"))]
    return Err("unsupported_platform");
    let f = OpenOptions::new()
        .read(true)
        .custom_flags(0x20000 | 0x800)
        .open(path)
        .map_err(|_| "read_failed")?;
    let m = f.metadata().map_err(|_| "read_failed")?;
    if !m.is_file() || (m.dev(), m.ino()) != (before.dev(), before.ino()) {
        return Err("input_replaced");
    }
    if m.len() > LIMIT as u64 {
        return Err("file_size_limit");
    }
    let mut bytes = vec![];
    f.take((LIMIT + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|_| "read_failed")?;
    if bytes.len() > LIMIT {
        return Err("file_size_limit");
    }
    Ok(bytes)
}
pub fn denied(now: &str, reason: &'static str, invoked: bool) -> Value {
    let when = if analysis::timestamp(now) {
        json!(now)
    } else {
        Value::Null
    };
    json!({"wrapper_schema_version":"1.0","status":"rejected","reason":reason,
        "evaluated_at_utc":when,"evaluation_clock":"caller_supplied","consumer_invoked":invoked,
        "trust_scope":"offline_synthetic_fixture_only","source_authentication_verified":false,
        "account_existence_verified":false,"transaction_success_verified":false,"action_authorized":false,"analysis":null})
}
pub fn process(bytes: &[u8], now: &str, max: u64, target: &str, policy_id: &str) -> Value {
    process_with_consumer(bytes, now, max, target, policy_id, analyze_snapshot)
}
pub fn process_with_consumer<F>(
    bytes: &[u8],
    now: &str,
    max: u64,
    target: &str,
    policy_id: &str,
    consumer: F,
) -> Value
where
    F: FnOnce(&[u8]) -> Result<Value, &'static str>,
{
    let checked = match validate_fixture(bytes, now, max, target, policy_id) {
        Ok(v) => v,
        Err(v) => return v,
    };
    let p = checked.policy;
    let digest = checked.digest;
    // Policy identity/source agreement AND exact pinned fixture bytes required.
    // Neither this hash nor a declared source constitutes production authentication.
    let result = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| consumer(bytes))) {
        Ok(Ok(v)) => v,
        _ => return denied(now, "consumer_failed", true),
    };
    if result["analysis_schema_version"] != "1.0" || result["total_reports"] != 1 {
        return denied(now, "invalid_consumer_result", true);
    }
    json!({"wrapper_schema_version":"1.0","status":"analyzed","reason":"all_offline_fixture_checks_passed",
        "evaluated_at_utc":now,"max_age_ms":max,"evaluation_clock":"caller_supplied","consumer_invoked":true,
        "trust_scope":p["scope"],"source_policy_id":p["policy_id"],"fixture_producer_id":p["producer_id"],
        "source_report_sha256":digest,"source_authentication_verified":false,
        "account_existence_verified":false,"transaction_success_verified":false,"action_authorized":false,
        "gate":checked.gate,"analysis":result})
}
struct Snapshot(PathBuf);
impl Drop for Snapshot {
    fn drop(&mut self) {
        let _ = fs::remove_file(self.0.join("observation.json"));
        let _ = fs::remove_dir(&self.0);
    }
}
pub fn analyze_snapshot(bytes: &[u8]) -> Result<Value, &'static str> {
    let dir = std::env::temp_dir().join(format!(
        "rialo-gated-analysis-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::SeqCst)
    ));
    fs::DirBuilder::new()
        .mode(0o700)
        .create(&dir)
        .map_err(|_| "snapshot_create_failed")?;
    let snapshot = Snapshot(dir);
    let path = snapshot.0.join("observation.json");
    let mut f = OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&path)
        .map_err(|_| "snapshot_create_failed")?;
    f.write_all(bytes).map_err(|_| "snapshot_write_failed")?;
    drop(f);
    // Same bytes, no conversion; use precisely the existing consumer's implementation.
    let out = analysis::analyze(&[path.to_str().ok_or("snapshot_path_invalid")?.into()])?;
    let mut check = vec![];
    File::open(&path)
        .map_err(|_| "snapshot_read_failed")?
        .take((LIMIT + 1) as u64)
        .read_to_end(&mut check)
        .map_err(|_| "snapshot_read_failed")?;
    if check != bytes {
        return Err("snapshot_changed");
    }
    Ok(out)
}

pub struct Validated {
    pub policy: Value,
    pub gate: Value,
    pub digest: String,
}
pub fn validate_fixture(
    bytes: &[u8],
    now: &str,
    max: u64,
    target: &str,
    policy_id: &str,
) -> Result<Validated, Value> {
    if bytes.len() > LIMIT {
        return Err(denied(now, "file_size_limit", false));
    }
    if !["synthetic-v1", "synthetic-v2"].contains(&policy_id) {
        return Err(denied(now, "untrusted_source_policy", false));
    }
    let v = match analysis::parse(bytes) {
        Ok(v) => v,
        Err(e) => return Err(denied(now, e, false)),
    };
    if !v["query_attempted"].is_boolean() || !v["transport"].is_string() {
        return Err(denied(now, "invalid_required_field_type", false));
    }
    let p = policy_for(policy_id).ok_or_else(|| denied(now, "untrusted_source_policy", false))?;
    if v["network"] != p["network"] || v["operation"] != p["operation"] {
        return Err(denied(now, "unsupported_report_scope", false));
    }
    if v["data"]["address"] != target || p["target"] != target {
        return Err(denied(now, "target_mismatch", false));
    }
    if v["source"] != p["source"] || v["transport"] != v["source"]["transport"] {
        return Err(denied(now, "untrusted_source", false));
    }
    let admission = gate::prepare(bytes, now, max, target);
    if admission.latest_view().is_none() {
        let mut out = denied(now, "gate_denied", false);
        out["gate"] = admission.envelope().clone();
        return Err(out);
    }
    let digest = format!("{:x}", Sha256::digest(bytes));
    if p["sha256"] != digest {
        return Err(denied(now, "integrity_mismatch", false));
    }
    Ok(Validated {
        policy: p,
        gate: admission.envelope().clone(),
        digest,
    })
}

pub fn policy_for(id: &str) -> Option<Value> {
    match id {
        "synthetic-v1" => Some(policy()),
        "synthetic-v2" => Some(
            serde_json::from_str(include_str!(
                "../../tests/fixtures/trusted_sources/synthetic-v2.json"
            ))
            .expect("compiled synthetic-v2 policy"),
        ),
        _ => None,
    }
}
