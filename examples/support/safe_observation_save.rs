//! Linux offline fixture publisher. Dedicated explicit private directory only.
#[path = "gated_report_analysis.rs"]
pub(crate) mod wrapper;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    os::{
        fd::AsRawFd,
        unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt},
    },
    path::{Component, Path, PathBuf},
};
const DATA: &str = "observation.json";
const LOCK: &str = ".observation.lock";
const STAGE: &str = ".observation.pending";
const NOFOLLOW: i32 = 0x20000;
const DIRECTORY: i32 = 0x10000;
unsafe extern "C" {
    fn geteuid() -> u32;
}
fn uid() -> u32 {
    unsafe { geteuid() }
}
pub(crate) fn at(dir: &File, name: &str) -> PathBuf {
    PathBuf::from(format!("/proc/self/fd/{}/{}", dir.as_raw_fd(), name))
}
pub(crate) fn directory(path: &Path) -> Result<File, &'static str> {
    if !path.is_absolute()
        || path
            .to_string_lossy()
            .split('/')
            .any(|s| s == "." || s == "..")
    {
        return Err("invalid_destination");
    }
    let mut dir = OpenOptions::new()
        .read(true)
        .custom_flags(DIRECTORY | NOFOLLOW)
        .open("/")
        .map_err(|_| "destination_open_failed")?;
    for component in path.components() {
        if let Component::Normal(s) = component {
            let name = s.to_str().ok_or("invalid_destination")?;
            if [
                "secret",
                "credential",
                "wallet",
                "keypair",
                ".aws",
                ".ssh",
                ".env",
            ]
            .iter()
            .any(|x| name.to_lowercase().contains(x))
            {
                return Err("invalid_destination");
            }
            dir = OpenOptions::new()
                .read(true)
                .custom_flags(DIRECTORY | NOFOLLOW)
                .open(at(&dir, name))
                .map_err(|_| "unsafe_destination")?;
        }
    }
    let m = dir.metadata().map_err(|_| "destination_metadata_failed")?;
    if m.uid() != uid() || m.permissions().mode() & 0o077 != 0 {
        return Err("private_directory_required");
    }
    Ok(dir)
}
pub(crate) fn private_file(f: &File) -> Result<(), &'static str> {
    let m = f.metadata().map_err(|_| "file_metadata_failed")?;
    if !m.is_file() || m.uid() != uid() || m.nlink() != 1 || m.permissions().mode() & 0o077 != 0 {
        return Err("unsafe_store_file");
    }
    Ok(())
}
pub(crate) fn read(dir: &File, name: &str) -> Result<Option<Vec<u8>>, &'static str> {
    let f = match OpenOptions::new()
        .read(true)
        .custom_flags(NOFOLLOW | 0x800)
        .open(at(dir, name))
    {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err("unsafe_store_file"),
    };
    private_file(&f)?;
    if f.metadata().map_err(|_| "file_metadata_failed")?.len() > wrapper::LIMIT as u64 {
        return Err("file_size_limit");
    }
    let mut b = vec![];
    f.take((wrapper::LIMIT + 1) as u64)
        .read_to_end(&mut b)
        .map_err(|_| "store_read_failed")?;
    if b.len() > wrapper::LIMIT {
        return Err("file_size_limit");
    }
    Ok(Some(b))
}
pub(crate) fn unchanged(dir: &File, original: &Path, lock: &File) -> Result<(), &'static str> {
    let reopened = directory(original)?;
    let a = dir.metadata().map_err(|_| "store_changed")?;
    let b = reopened.metadata().map_err(|_| "store_changed")?;
    if (a.dev(), a.ino()) != (b.dev(), b.ino()) {
        return Err("store_changed");
    }
    let named = OpenOptions::new()
        .read(true)
        .custom_flags(NOFOLLOW)
        .open(at(dir, LOCK))
        .map_err(|_| "lock_changed")?;
    let held = lock.metadata().map_err(|_| "lock_changed")?;
    let m = named.metadata().map_err(|_| "lock_changed")?;
    if (held.dev(), held.ino()) != (m.dev(), m.ino()) {
        return Err("lock_changed");
    }
    private_file(&named)
}
#[derive(Clone, Copy)]
#[allow(dead_code)]
pub enum Fault {
    None,
    PartialWrite,
    CorruptStage,
    BeforeRename,
    AfterRename,
    ConsumerFailure,
}
struct Staged<'a> {
    dir: &'a File,
    active: bool,
}
impl Drop for Staged<'_> {
    fn drop(&mut self) {
        if self.active {
            let _ = fs::remove_file(at(self.dir, STAGE));
        }
    }
}
pub fn save(
    bytes: &[u8],
    destination: &Path,
    now: &str,
    max: u64,
    target: &str,
    policy: &str,
) -> Value {
    save_inner(bytes, destination, now, max, target, policy, Fault::None)
}
#[cfg(test)]
pub fn save_with_fault(
    bytes: &[u8],
    destination: &Path,
    now: &str,
    max: u64,
    target: &str,
    policy: &str,
    fault: Fault,
) -> Value {
    save_inner(bytes, destination, now, max, target, policy, fault)
}
fn save_inner(
    bytes: &[u8],
    destination: &Path,
    now: &str,
    max: u64,
    target: &str,
    policy: &str,
    fault: Fault,
) -> Value {
    let checked = match wrapper::validate_fixture(bytes, now, max, target, policy) {
        Ok(v) => v,
        Err(v) => return v,
    };
    if destination.file_name().and_then(|s| s.to_str()) != Some(DATA) {
        return wrapper::denied(now, "invalid_destination", false);
    }
    let result = publish(bytes, destination, now, target, &checked.digest, fault);
    match result {
        Err(e) => wrapper::denied(now, e, false),
        Ok(None) => {
            json!({"status":"duplicate_skipped","reason":"identical_committed_fixture","consumer_invoked":false,"analysis":null,"evaluated_at_utc":now,"source_authentication":"UNVERIFIED","production_use_allowed":false})
        }
        Ok(Some(saved)) => {
            // Publication completed under lock; wrapper revalidates the same bytes, never a raw fallback.
            let mut out = if matches!(fault, Fault::ConsumerFailure) {
                wrapper::process_with_consumer(&saved, now, max, target, policy, |_| {
                    Err("synthetic consumer failure")
                })
            } else {
                wrapper::process(&saved, now, max, target, policy)
            };
            out["save_status"] = json!("atomically_committed");
            out["source_authentication"] = json!("UNVERIFIED");
            out["production_use_allowed"] = json!(false);
            out["provenance"] = json!({"producer_id":checked.policy["producer_id"],"source":checked.policy["source"],"acquisition_method":checked.policy["source"]["rpc_method"],"observation_completed_at_utc":checked.gate["latest_observation"]["observation_completed_at_utc"],"network":checked.policy["network"],"target":target,"validation_scope":"synthetic_fixture_policy_only","policy_id":policy,"sha256":checked.digest});
            out
        }
    }
}
fn publish(
    bytes: &[u8],
    destination: &Path,
    now: &str,
    target: &str,
    digest: &str,
    fault: Fault,
) -> Result<Option<Vec<u8>>, &'static str> {
    publish_observed(bytes, destination, now, target, digest, fault, &|_| Ok(()))
}
pub(crate) fn publish_observed(
    bytes: &[u8],
    destination: &Path,
    now: &str,
    target: &str,
    digest: &str,
    fault: Fault,
    checkpoint: &impl Fn(&str) -> Result<(), &'static str>,
) -> Result<Option<Vec<u8>>, &'static str> {
    let parent = destination.parent().ok_or("invalid_destination")?;
    let dir = directory(parent)?;
    for entry in fs::read_dir(at(&dir, "")).map_err(|_| "destination_read_failed")? {
        let name = entry.map_err(|_| "destination_read_failed")?.file_name();
        if ![DATA, LOCK, STAGE].iter().any(|n| name == *n) {
            return Err("dedicated_store_required");
        }
    }
    let lock = OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .mode(0o600)
        .custom_flags(NOFOLLOW | 0x800)
        .open(at(&dir, LOCK))
        .map_err(|_| "lock_open_failed")?;
    private_file(&lock)?;
    lock.try_lock().map_err(|_| "store_busy")?;
    unchanged(&dir, parent, &lock)?;
    if fs::symlink_metadata(at(&dir, STAGE)).is_ok() {
        return Err("pending_recovery_required");
    }
    if let Some(old) = read(&dir, DATA)? {
        let old_digest = format!("{:x}", Sha256::digest(&old));
        let old_policy = ["synthetic-v1", "synthetic-v2"]
            .into_iter()
            .find(|id| wrapper::policy_for(id).is_some_and(|p| p["sha256"] == old_digest))
            .ok_or("unrecognized_committed_data")?;
        wrapper::validate_fixture(&old, now, u64::MAX, target, old_policy)
            .map_err(|_| "invalid_committed_data")?;
        if old_digest == digest {
            return Ok(None);
        }
        let previous: Value = serde_json::from_slice(&old).map_err(|_| "invalid_committed_data")?;
        let next: Value = serde_json::from_slice(bytes).map_err(|_| "invalid_input")?;
        if next["observation_completed_at_utc"].as_str()
            <= previous["observation_completed_at_utc"].as_str()
        {
            return Err("older_observation_rejected");
        }
    }
    let mut f = OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .custom_flags(NOFOLLOW)
        .open(at(&dir, STAGE))
        .map_err(|_| "stage_create_failed")?;
    let mut stage = Staged {
        dir: &dir,
        active: true,
    };
    checkpoint("data_stage_created")?;
    if matches!(fault, Fault::PartialWrite) {
        f.write_all(&bytes[..bytes.len() / 2])
            .map_err(|_| "stage_write_failed")?;
        return Err("injected_partial_write");
    }
    f.write_all(&bytes[..bytes.len() / 2])
        .map_err(|_| "stage_write_failed")?;
    checkpoint("data_partial_write")?;
    f.write_all(&bytes[bytes.len() / 2..])
        .map_err(|_| "stage_write_failed")?;
    checkpoint("data_before_fsync")?;
    f.sync_all().map_err(|_| "stage_sync_failed")?;
    drop(f);
    if matches!(fault, Fault::CorruptStage) {
        fs::write(at(&dir, STAGE), b"{").map_err(|_| "stage_write_failed")?;
    }
    if read(&dir, STAGE)?.as_deref() != Some(bytes) {
        return Err("staged_verification_failed");
    }
    if matches!(fault, Fault::BeforeRename) {
        return Err("injected_before_rename");
    }
    unchanged(&dir, parent, &lock)?;
    checkpoint("data_before_rename")?;
    fs::rename(at(&dir, STAGE), at(&dir, DATA)).map_err(|_| "commit_failed")?;
    stage.active = false;
    checkpoint("data_after_rename")?;
    if matches!(fault, Fault::AfterRename) {
        return Err("commit_durability_unknown");
    }
    dir.sync_all().map_err(|_| "commit_durability_unknown")?;
    // Lock serializes publication/duplicate recognition. No automatic analysis retry is provided.
    let saved = read(&dir, DATA)?.ok_or("committed_read_failed")?;
    if saved != bytes {
        return Err("committed_verification_failed");
    }
    Ok(Some(saved))
}
