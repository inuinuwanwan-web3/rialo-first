//! Offline simulated independent anchor. Memory-only, not TPM, a signature or a real trust root.
#[path = "audited_observation_save.rs"]
mod audited;
#[path = "persistent_mock_registry.rs"]
pub mod registry;
use registry::{Event, Registry};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::path::Path;
type R<T> = Result<T, &'static str>;
fn fingerprint(events: &[Event]) -> String {
    format!(
        "{:x}",
        Sha256::digest(serde_json::to_vec(events).expect("typed mock events"))
    )
}
struct Pin {
    generation: usize,
    digest: String,
}
/// Only explicit test capture can enroll. There is no JSON/self-claim constructor.
/// Independent from disk rollback ONLY while the trusted test parent retains this object.
#[derive(Default)]
pub struct MockAnchor {
    pin: Option<Pin>,
}
impl MockAnchor {
    pub fn capture_for_test(registry: &Registry) -> R<Self> {
        let events = registry.events()?;
        Ok(Self {
            pin: Some(Pin {
                generation: events.len(),
                digest: fingerprint(&events),
            }),
        })
    }
    fn prefix(&self, events: &[Event]) -> R<&Pin> {
        let pin = self.pin.as_ref().ok_or("anchor_unavailable")?;
        if events.len() < pin.generation {
            return Err("anchor_stale_state");
        }
        if fingerprint(&events[..pin.generation]) != pin.digest {
            return Err("anchor_history_mismatch");
        }
        Ok(pin)
    }
    /// Explicit acknowledgement of a fully committed extension; old prefix must be unchanged.
    pub fn advance_for_test(&mut self, registry: &Registry) -> R<()> {
        let events = registry.events().map_err(|_| "anchor_registry_invalid")?;
        self.prefix(&events)?;
        self.pin = Some(Pin {
            generation: events.len(),
            digest: fingerprint(&events),
        });
        Ok(())
    }
    pub fn check(&self, registry: &Registry) -> R<()> {
        let events = registry.events().map_err(|_| "anchor_registry_invalid")?;
        self.check_events(&events)
    }
    fn check_events(&self, events: &[Event]) -> R<()> {
        let pin = self.prefix(events)?;
        if events.len() != pin.generation {
            return Err("anchor_not_current");
        }
        Ok(())
    }
    pub fn run(
        &self,
        registry: &Registry,
        a: &registry::verifier::adapter::Acquisition,
        store: &Path,
        id: &str,
        now: &str,
        max: u64,
        target: &str,
    ) -> Value {
        let admission = std::cell::Cell::new(None);
        let candidate = registry.run_with_guard(a, store, id, now, max, target, &|events| {
            let checked = self.check_events(events);
            admission.set(Some(checked));
            checked
        });
        let checked = admission.get().unwrap_or(Err("anchor_registry_invalid"));
        let mut out = match checked {
            Ok(()) => candidate,
            Err(reason) => {
                let (source, revision, policy) = a.identity();
                // Existing durable rejection audit. Failure to audit never admits the consumer.
                audited::run_mock_with_hook(
                    a.bytes(),
                    store,
                    id,
                    now,
                    max,
                    target,
                    policy,
                    audited::MockAdmission {
                        source_id: source,
                        revision,
                        rejection: Some(reason),
                    },
                    &|_| Ok(()),
                )
            }
        };
        out["mock_anchor_decision"] = json!(if checked.is_ok() {
            "MATCHED_TEST_MEMORY"
        } else {
            "REJECTED"
        });
        out["mock_anchor_reason"] = json!(checked.err());
        out["independent_production_anchor_verified"] = json!(false);
        out["anchor_scope"] = json!("OFFLINE_TEST_PARENT_MEMORY_ONLY");
        out["production_use_allowed"] = json!(false);
        out["real_authentication_verified"] = json!(false);
        out
    }
}
