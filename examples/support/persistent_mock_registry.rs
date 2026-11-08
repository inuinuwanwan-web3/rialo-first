//! OFFLINE MOCK ONLY. Two explicitly selected private stores; no real trust authority.
#[path = "../../src/offline_reports/mod.rs"]
mod reports;
#[path = "safe_observation_save.rs"]
mod safe;
#[path = "offline_source_verifier.rs"]
pub mod verifier;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::Write,
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
};
type R<T> = Result<T, &'static str>;
const DATA: &str = "registry.json";
const HEAD: &str = "head.json";
const TX: &str = "transaction.json";
const STAGE: &str = ".registry.pending";
const CAP: usize = 128;
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Event {
    pub seq: u64,
    pub action: String,
    pub revision: u64,
    pub at_utc: String,
}
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    version: u32,
    scope: String,
    production_use_allowed: bool,
    mock_policy: String,
    events: Vec<Event>,
}
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Head {
    generation: u64,
    sha256: String,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Transaction {
    before: Snapshot,
    after: Snapshot,
}
fn hash(b: &[u8]) -> String {
    format!("{:x}", Sha256::digest(b))
}
fn bytes<T: Serialize>(v: &T) -> R<Vec<u8>> {
    serde_json::to_vec(v).map_err(|_| "registry_encode_failed")
}
fn read<T: for<'a> Deserialize<'a>>(dir: &File, name: &str) -> R<T> {
    let b = safe::read(dir, name)?.ok_or("registry_file_missing")?;
    serde_json::from_slice(&b).map_err(|_| "registry_invalid_json")
}
fn head(s: &Snapshot) -> R<Head> {
    Ok(Head {
        generation: s.events.len() as u64,
        sha256: hash(&bytes(s)?),
    })
}
// Reconstruct state from complete management audit; no independently mutable auth flag.
fn state(s: &Snapshot) -> R<(u64, bool)> {
    if s.version != 1
        || s.scope != "OFFLINE_MOCK_ONLY"
        || s.production_use_allowed
        || s.mock_policy.as_bytes() != verifier::FIXTURE
        || s.events.len() > CAP
    {
        return Err("registry_invalid_scope");
    }
    let (mut revision, mut revoked, mut time) = (0, false, 0);
    for (i, e) in s.events.iter().enumerate() {
        let now = reports::timestamp_millis(&e.at_utc).map_err(|_| "registry_invalid_time")?;
        if e.seq != i as u64 + 1 || now < time {
            return Err("registry_invalid_sequence");
        }
        match e.action.as_str() {
            "register" if revision == 0 && e.revision == 1 => revision = 1,
            "update" if revision > 0 && !revoked && e.revision > revision => revision = e.revision,
            "revoke" if revision > 0 && !revoked && e.revision > revision => {
                revision = e.revision;
                revoked = true;
            }
            "recover" if e.revision == revision => {}
            _ => return Err("registry_invalid_transition"),
        }
        time = now;
    }
    Ok((revision, revoked))
}
pub(crate) struct Store {
    dir: File,
    lock: File,
    path: PathBuf,
}
impl Store {
    pub(crate) fn open(path: &Path, allowed: &[&str]) -> R<Self> {
        let dir = safe::directory(path)?;
        for entry in fs::read_dir(safe::at(&dir, "")).map_err(|_| "registry_directory_failed")? {
            let name = entry.map_err(|_| "registry_directory_failed")?.file_name();
            if !allowed.iter().any(|v| name == *v) {
                return Err("dedicated_registry_store_required");
            }
        }
        let lock = OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .mode(0o600)
            .custom_flags(0x20000 | 0x800)
            .open(safe::at(&dir, ".observation.lock"))
            .map_err(|_| "registry_lock_failed")?;
        safe::private_file(&lock)?;
        lock.try_lock().map_err(|_| "registry_busy")?;
        safe::unchanged(&dir, path, &lock)?;
        Ok(Self {
            dir,
            lock,
            path: path.to_owned(),
        })
    }
    // Internal reuse by the offline Anchor store; no public Registry API change.
    pub(crate) fn read_bytes(&self, name: &str) -> R<Option<Vec<u8>>> {
        self.check()?;
        safe::read(&self.dir, name)
    }
    pub(crate) fn stage_present(&self) -> bool {
        self.exists(STAGE)
    }
    fn check(&self) -> R<()> {
        safe::unchanged(&self.dir, &self.path, &self.lock)
    }
    fn exists(&self, name: &str) -> bool {
        fs::symlink_metadata(safe::at(&self.dir, name)).is_ok()
    }
    pub(crate) fn atomic<T: Serialize>(
        &self,
        name: &str,
        value: &T,
        hook: &impl Fn(&str) -> R<()>,
    ) -> R<()> {
        self.check()?;
        let b = bytes(value)?;
        if b.len() > 1048576 {
            return Err("registry_size_limit");
        }
        // Validate existing destination too; never replace a symlink/hardlinked/public file.
        let _ = safe::read(&self.dir, name)?;
        let mut f = OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .custom_flags(0x20000)
            .open(safe::at(&self.dir, STAGE))
            .map_err(|_| "registry_stage_failed")?;
        hook(&format!("{name}:created"))?;
        f.write_all(&b[..b.len() / 2])
            .map_err(|_| "registry_write_failed")?;
        hook(&format!("{name}:partial"))?;
        f.write_all(&b[b.len() / 2..])
            .map_err(|_| "registry_write_failed")?;
        hook(&format!("{name}:before_fsync"))?;
        f.sync_all().map_err(|_| "registry_fsync_failed")?;
        hook(&format!("{name}:after_fsync"))?;
        drop(f);
        if safe::read(&self.dir, STAGE)?.as_deref() != Some(b.as_slice()) {
            return Err("registry_stage_invalid");
        }
        self.check()?;
        hook(&format!("{name}:before_rename"))?;
        fs::rename(safe::at(&self.dir, STAGE), safe::at(&self.dir, name))
            .map_err(|_| "registry_rename_failed")?;
        hook(&format!("{name}:after_rename"))?;
        self.dir
            .sync_all()
            .map_err(|_| "registry_durability_unknown")?;
        hook(&format!("{name}:committed"))?;
        Ok(())
    }
    pub(crate) fn remove(&self, name: &str) -> R<()> {
        self.check()?;
        // Do not follow or silently unlink an unsafe pending file during recovery.
        if safe::read(&self.dir, name)?.is_some() {
            fs::remove_file(safe::at(&self.dir, name)).map_err(|_| "registry_cleanup_failed")?;
        }
        self.dir
            .sync_all()
            .map_err(|_| "registry_durability_unknown")
    }
}
pub struct Registry {
    data: Store,
    witness: Store,
}
impl Registry {
    fn stores(path: &Path, witness: &Path) -> R<Self> {
        // Distinct sibling/independent stores; witness must be retained outside data rollback scope.
        if path.starts_with(witness) || witness.starts_with(path) {
            return Err("separate_witness_required");
        }
        let data = Store::open(path, &[DATA, TX, STAGE, ".observation.lock"])?;
        let witness = Store::open(witness, &[HEAD, STAGE, ".observation.lock"])?;
        let a = data
            .dir
            .metadata()
            .map_err(|_| "registry_metadata_failed")?;
        let b = witness
            .dir
            .metadata()
            .map_err(|_| "registry_metadata_failed")?;
        if (a.dev(), a.ino()) == (b.dev(), b.ino()) {
            return Err("separate_witness_required");
        }
        Ok(Self { data, witness })
    }
    /// Explicit bootstrap only. Missing/corrupt existing stores are never auto-initialized.
    pub fn initialize(path: &Path, witness: &Path) -> R<()> {
        let r = Self::stores(path, witness)?;
        if r.data.exists(DATA)
            || r.data.exists(TX)
            || r.data.exists(STAGE)
            || r.witness.exists(HEAD)
            || r.witness.exists(STAGE)
        {
            return Err("registry_already_initialized_or_incomplete");
        }
        let s = Snapshot {
            version: 1,
            scope: "OFFLINE_MOCK_ONLY".into(),
            production_use_allowed: false,
            mock_policy: String::from_utf8(verifier::FIXTURE.to_vec())
                .expect("compiled mock policy"),
            events: vec![],
        };
        r.data.atomic(DATA, &s, &|_| Ok(()))?;
        r.witness.atomic(HEAD, &head(&s)?, &|_| Ok(()))
    }
    pub fn open(path: &Path, witness: &Path) -> R<Self> {
        let r = Self::stores(path, witness)?;
        r.load()?;
        Ok(r)
    }
    fn pending(&self) -> bool {
        self.data.exists(TX) || self.data.exists(STAGE) || self.witness.exists(STAGE)
    }
    fn load(&self) -> R<Snapshot> {
        self.data.check()?;
        self.witness.check()?;
        if self.pending() {
            return Err("registry_recovery_required");
        }
        let s: Snapshot = read(&self.data.dir, DATA)?;
        state(&s)?;
        let h: Head = read(&self.witness.dir, HEAD)?;
        if h != head(&s)? {
            return Err("registry_witness_mismatch");
        }
        Ok(s)
    }
    pub fn events(&self) -> R<Vec<Event>> {
        Ok(self.load()?.events)
    }
    pub fn generation(&self) -> R<u64> {
        Ok(self.load()?.events.len() as u64)
    }
    pub fn register(&self, policy: &[u8], expected: u64, now: &str) -> R<()> {
        let mut v = verifier::Verifier::default();
        v.register_mock(policy)?;
        self.mutate("register", 1, expected, now, &|_| Ok(()))
    }
    pub fn update(&self, revision: u64, expected: u64, now: &str) -> R<()> {
        self.mutate("update", revision, expected, now, &|_| Ok(()))
    }
    pub fn revoke(&self, revision: u64, expected: u64, now: &str) -> R<()> {
        self.mutate("revoke", revision, expected, now, &|_| Ok(()))
    }
    pub fn change_with_hook(
        &self,
        action: &str,
        revision: u64,
        expected: u64,
        now: &str,
        hook: &impl Fn(&str) -> R<()>,
    ) -> R<()> {
        if !["update", "revoke"].contains(&action) {
            return Err("invalid_management_action");
        }
        self.mutate(action, revision, expected, now, hook)
    }
    fn mutate(
        &self,
        action: &str,
        revision: u64,
        expected: u64,
        now: &str,
        hook: &impl Fn(&str) -> R<()>,
    ) -> R<()> {
        let before = self.load()?;
        if before.events.len() as u64 != expected {
            return Err("registry_update_conflict");
        }
        if before.events.len() >= CAP {
            return Err("registry_audit_full");
        }
        let mut after = before.clone();
        after.events.push(Event {
            seq: expected + 1,
            action: action.into(),
            revision,
            at_utc: now.into(),
        });
        state(&after)?;
        // The audit IS the registry state: no state-only commit when audit write fails.
        let tx = Transaction { before, after };
        self.data.atomic(TX, &tx, hook)?;
        self.data.atomic(DATA, &tx.after, hook)?;
        self.witness.atomic(HEAD, &head(&tx.after)?, hook)?;
        self.data.remove(TX)?;
        hook("transaction:complete")
    }
    /// Explicit recovery only. Select only the snapshot already acknowledged by witness.
    /// It does not replay uncommitted updates or invoke any consumer.
    pub fn recover(path: &Path, witness: &Path, now: &str) -> R<()> {
        let r = Self::stores(path, witness)?;
        if !r.pending() {
            r.load()?;
            return Err("registry_recovery_not_needed");
        }
        let h: Head = read(&r.witness.dir, HEAD)?;
        let chosen: Snapshot = if r.data.exists(TX) {
            let tx: Transaction = read(&r.data.dir, TX)?;
            state(&tx.before)?;
            state(&tx.after)?;
            if tx.after.events.len() != tx.before.events.len() + 1
                || !tx.after.events.starts_with(&tx.before.events)
            {
                return Err("registry_invalid_transaction");
            }
            if head(&tx.after)? == h {
                tx.after
            } else if head(&tx.before)? == h {
                tx.before
            } else {
                return Err("registry_witness_mismatch");
            }
        } else {
            let s: Snapshot = read(&r.data.dir, DATA)?;
            state(&s)?;
            if head(&s)? != h {
                return Err("registry_witness_mismatch");
            }
            s
        };
        // Verify candidate and clock/cap before cleanup. No permissive recovery on malformed files.
        let (revision, _) = state(&chosen)?;
        let mut proposed = chosen.clone();
        proposed.events.push(Event {
            seq: chosen.events.len() as u64 + 1,
            action: "recover".into(),
            revision,
            at_utc: now.into(),
        });
        state(&proposed)?;
        // Current complete JSON must be safe, even if an interrupted update wrote a newer state.
        let _: Snapshot = read(&r.data.dir, DATA)?;
        r.data.remove(STAGE)?;
        r.witness.remove(STAGE)?;
        r.data.atomic(DATA, &chosen, &|_| Ok(()))?;
        r.data.remove(TX)?;
        // Record recovery durably as a new transaction. If interrupted, normal admission stays blocked.
        r.mutate(
            "recover",
            revision,
            chosen.events.len() as u64,
            now,
            &|_| Ok(()),
        )
    }
    pub fn run(
        &self,
        a: &verifier::adapter::Acquisition,
        consumer_store: &Path,
        id: &str,
        now: &str,
        max_age_ms: u64,
        target: &str,
    ) -> Value {
        self.run_with_guard(a, consumer_store, id, now, max_age_ms, target, &|_| Ok(()))
    }
    /// Check the same loaded snapshot used to restore the Verifier, avoiding a second-read gap.
    pub(crate) fn run_with_guard(
        &self,
        a: &verifier::adapter::Acquisition,
        consumer_store: &Path,
        id: &str,
        now: &str,
        max_age_ms: u64,
        target: &str,
        guard: &impl Fn(&[Event]) -> R<()>,
    ) -> Value {
        let result = (|| {
            let s = self.load()?;
            guard(&s.events)?;
            let (revision, revoked) = state(&s)?;
            let v = if revision == 0 {
                verifier::Verifier::default()
            } else {
                verifier::Verifier::restore_mock(revision, revoked)?
            };
            Ok::<_, &'static str>(v.run(a, consumer_store, id, now, max_age_ms, target))
        })();
        match result {
            Ok(mut v) => {
                v["registry_scope"] = json!("OFFLINE_MOCK_ONLY");
                v
            }
            Err(e) => {
                json!({"status":"blocked","reason":e,"consumer_invoked":false,"source_authentication":"UNVERIFIED","production_use_allowed":false,"real_authentication_verified":false,"registry_scope":"OFFLINE_MOCK_ONLY"})
            }
        }
    }
}
