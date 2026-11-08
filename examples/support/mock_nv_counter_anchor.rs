//! OFFLINE ONLY. Counter + independently retained binding/journal oracle.
//! The protected digest/journal are ADDITIONAL MOCK ASSUMPTIONS, not NV Counter capabilities.
//! Cloning/restoring this entire object defeats protection. No hardware, disk or network APIs.
#[path = "persistent_mock_registry.rs"]
pub mod registry;
use registry::{Event, Registry};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::path::Path;
type R<T> = Result<T, &'static str>;
fn digest(events: &[Event]) -> String {
    format!(
        "{:x}",
        Sha256::digest(serde_json::to_vec(events).expect("typed mock events"))
    )
}
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Binding {
    counter: u64,
    generation: usize,
    digest: String,
}
impl Binding {
    fn matches(&self, events: &[Event]) -> bool {
        events.len() == self.generation && digest(events) == self.digest
    }
}
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Pending {
    next: Binding,
}
/// Test-parent memory represents BOTH the counter and a separately trusted binding authority.
/// This is not durable storage, authenticated enrollment, TPM emulation, or production trust.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MockNvCounterAnchor {
    counter: u64,
    binding: Binding,
    pending: Option<Pending>,
}
impl MockNvCounterAnchor {
    pub fn enroll_for_test(registry: &Registry) -> R<Self> {
        let events = registry.events()?;
        Ok(Self {
            counter: 0,
            binding: Binding {
                counter: 0,
                generation: events.len(),
                digest: digest(&events),
            },
            pending: None,
        })
    }
    // Transport only: callers MUST verify an independently retained expected store digest first.
    pub(crate) fn validate_persisted_for_test(&self) -> R<()> {
        let valid = |b: &Binding| {
            b.generation <= 128
                && b.digest.len() == 64
                && b.digest
                    .bytes()
                    .all(|v| v.is_ascii_digit() || (b'a'..=b'f').contains(&v))
        };
        if !valid(&self.binding) {
            return Err("invalid_binding");
        }
        match &self.pending {
            None => self.consistent(),
            Some(p) => {
                if !valid(&p.next)
                    || self.binding.counter.checked_add(1) != Some(p.next.counter)
                    || self.binding.generation.checked_add(1) != Some(p.next.generation)
                    || (self.counter != self.binding.counter && self.counter != p.next.counter)
                {
                    return Err("invalid_pending_transition");
                }
                Ok(())
            }
        }
    }
    pub(crate) fn validate_successor_for_test(&self, next: &Self) -> R<()> {
        self.validate_persisted_for_test()?;
        next.validate_persisted_for_test()?;
        let allowed = match (&self.pending, &next.pending) {
            (None, Some(_)) => self.binding == next.binding && self.counter == next.counter,
            (Some(old), Some(new)) => {
                old == new
                    && self.binding == next.binding
                    && self.counter == self.binding.counter
                    && next.counter == old.next.counter
            }
            (Some(_old), None) if self.counter == self.binding.counter => {
                next.binding == self.binding && next.counter == self.counter
            }
            (Some(old), None) => next.binding == old.next && next.counter == self.counter,
            _ => false,
        };
        if !allowed {
            return Err("illegal_anchor_transition");
        }
        Ok(())
    }
    pub fn counter(&self) -> u64 {
        self.counter
    }
    fn consistent(&self) -> R<()> {
        if self.counter != self.binding.counter {
            return Err("counter_binding_mismatch");
        }
        Ok(())
    }
    fn check_events(&self, events: &[Event]) -> R<()> {
        if self.pending.is_some() {
            return Err("recovery_required");
        }
        self.consistent()?;
        if !self.binding.matches(events) {
            return Err("history_binding_mismatch");
        }
        Ok(())
    }
    pub fn check(&self, registry: &Registry) -> R<()> {
        self.check_events(&registry.events()?)
    }
    /// Candidate Registry update is already locally committed. Consumer stays denied until finish.
    /// Registry validation and complete event prefix are reused; one NEW event per counter step.
    pub fn prepare_for_test(&mut self, registry: &Registry) -> R<()> {
        if self.pending.is_some() {
            return Err("recovery_required");
        }
        self.consistent()?;
        let events = registry.events()?;
        if events.len()
            != self
                .binding
                .generation
                .checked_add(1)
                .ok_or("generation_overflow")?
        {
            return Err("not_single_extension");
        }
        if digest(&events[..self.binding.generation]) != self.binding.digest {
            return Err("history_prefix_mismatch");
        }
        let next = self.counter.checked_add(1).ok_or("counter_overflow")?;
        self.pending = Some(Pending {
            next: Binding {
                counter: next,
                generation: events.len(),
                digest: digest(&events),
            },
        });
        Ok(())
    }
    pub fn increment_for_test(&mut self) -> R<()> {
        let pending = self.pending.as_ref().ok_or("no_pending_update")?;
        self.consistent()?;
        if self.counter.checked_add(1) != Some(pending.next.counter) {
            return Err("unexpected_counter_step");
        }
        self.counter = pending.next.counter;
        Ok(())
    }
    pub fn finish_for_test(&mut self, registry: &Registry) -> R<()> {
        let pending = self.pending.as_ref().ok_or("no_pending_update")?;
        if self.counter != pending.next.counter {
            return Err("counter_not_advanced");
        }
        if !pending.next.matches(&registry.events()?) {
            return Err("pending_history_mismatch");
        }
        self.binding = pending.next.clone();
        self.pending = None;
        Ok(())
    }
    /// Explicit recovery only: abort unadvanced update if old Registry restored, OR complete
    /// advanced update matching the retained trusted intent. Never guess, increment, or reenroll.
    pub fn recover_for_test(&mut self, registry: &Registry) -> R<&'static str> {
        let events = registry.events()?;
        let pending = self.pending.as_ref().ok_or("no_pending_update")?;
        if self.counter == self.binding.counter && self.binding.matches(&events) {
            self.pending = None;
            return Ok("ABORTED_BEFORE_INCREMENT");
        }
        if self.counter == pending.next.counter && pending.next.matches(&events) {
            self.finish_for_test(registry)?;
            return Ok("COMPLETED_FROM_RETAINED_INTENT");
        }
        Err("ambiguous_recovery_denied")
    }
    /// Reuse exact loaded snapshot before the existing Verifier/consumer. No raw bypass on error.
    pub fn run(
        &self,
        registry: &Registry,
        a: &registry::verifier::adapter::Acquisition,
        store: &Path,
        id: &str,
        now: &str,
        max_age_ms: u64,
        target: &str,
    ) -> Value {
        let mut out = registry.run_with_guard(a, store, id, now, max_age_ms, target, &|events| {
            self.check_events(events)
        });
        out["anchor_scope"] = json!("OFFLINE_COUNTER_PLUS_TRUSTED_BINDING_ORACLE");
        out["production_use_allowed"] = json!(false);
        out["independent_production_anchor_verified"] = json!(false);
        out
    }
    #[cfg(test)]
    pub fn corrupt_counter_for_attack(&mut self, value: u64) {
        self.counter = value;
    }
    #[cfg(test)]
    pub fn corrupt_digest_for_attack(&mut self) {
        self.binding.digest = "0".repeat(64);
    }
    #[cfg(test)]
    pub fn exhaust_counter_for_test(&mut self) {
        self.counter = u64::MAX;
        self.binding.counter = u64::MAX;
    }
}
