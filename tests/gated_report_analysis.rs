#[path = "../examples/support/gated_report_analysis.rs"]
mod wrapper;
use serde_json::{Value, json};
use std::cell::Cell;
const BYTES: &[u8] = include_bytes!("fixtures/observation_metadata/synthetic-1.json");
const TARGET: &str = "11111111111111111111111111111111";
const NOW: &str = "1970-01-01T00:00:09.000Z";
fn run(b: &[u8], now: &str, max: u64) -> Value {
    wrapper::process(b, now, max, TARGET, "synthetic-v1")
}
fn deny(b: &[u8], now: &str, max: u64) -> Value {
    let called = Cell::new(false);
    let v = wrapper::process_with_consumer(b, now, max, TARGET, "synthetic-v1", |_| {
        called.set(true);
        Ok(json!({}))
    });
    assert_eq!(v["status"], "rejected");
    assert!(!called.get());
    assert_eq!(v["consumer_invoked"], false);
    v
}
fn changed(f: impl FnOnce(&mut Value)) -> Vec<u8> {
    let mut v: Value = serde_json::from_slice(BYTES).unwrap();
    f(&mut v);
    serde_json::to_vec(&v).unwrap()
}
#[test]
fn normal_fixture_reaches_existing_analyzer() {
    let v = run(BYTES, NOW, 7000);
    assert_eq!(v["status"], "analyzed");
    assert_eq!(v["analysis"]["total_reports"], 1);
    assert_eq!(v["analysis"]["not_found"], 1);
    assert_eq!(v["consumer_invoked"], true);
}
#[test]
fn fresh_absence_is_not_presence_tx_or_permission() {
    let v = run(BYTES, NOW, 7000);
    for k in [
        "account_existence_verified",
        "transaction_success_verified",
        "action_authorized",
        "source_authentication_verified",
    ] {
        assert_eq!(v[k], false);
    }
    assert_eq!(v["trust_scope"], "offline_synthetic_fixture_only");
}
#[test]
fn stale_never_reaches_consumer() {
    let v = deny(BYTES, NOW, 6999);
    assert_eq!(v["gate"]["freshness"], "stale");
}
#[test]
fn unknown_never_reaches_consumer() {
    let b = changed(|v| v["query_attempted"] = json!(false));
    let v = deny(&b, NOW, 7000);
    assert_eq!(v["gate"]["freshness"], "unknown");
}
#[test]
fn future_never_reaches_consumer() {
    let v = deny(BYTES, "1970-01-01T00:00:08.999Z", 7000);
    assert_eq!(v["gate"]["reason"], "future_timestamp");
}
#[test]
fn wrong_target_denied() {
    let called = Cell::new(false);
    let v = wrapper::process_with_consumer(
        BYTES,
        NOW,
        7000,
        "FAyTs54yLpZ4KRHot8dVpJaoJJAibwkfEi9ck3NjHVc6",
        "synthetic-v1",
        |_| {
            called.set(true);
            Ok(json!({}))
        },
    );
    assert_eq!(v["reason"], "target_mismatch");
    assert!(!called.get());
}
#[test]
fn unknown_source_denied() {
    let b = changed(|v| v["source"]["endpoint"] = json!("https://untrusted.invalid/"));
    assert_eq!(deny(&b, NOW, 7000)["reason"], "invalid_observation_source");
}
#[test]
fn unknown_policy_denied() {
    assert_eq!(
        wrapper::process(BYTES, NOW, 7000, TARGET, "production")["reason"],
        "untrusted_source_policy"
    );
}
#[test]
fn tampered_slot_is_denied_even_when_fresh() {
    let b = changed(|v| v["context"]["slot"] = json!(999));
    assert_eq!(deny(&b, NOW, 7000)["reason"], "integrity_mismatch");
}
#[test]
fn malformed_json_denied() {
    assert_eq!(deny(b"{", NOW, 7000)["reason"], "invalid_json");
}
#[test]
fn missing_required_field_denied() {
    let b = changed(|v| {
        v.as_object_mut().unwrap().remove("timestamp_utc");
    });
    deny(&b, NOW, 7000);
}
#[test]
fn wrong_required_type_denied() {
    let b = changed(|v| v["query_attempted"] = json!("true"));
    assert_eq!(deny(&b, NOW, 7000)["reason"], "invalid_required_field_type");
}
#[test]
fn cached_gate_envelope_cannot_replace_original_report() {
    let v = run(BYTES, NOW, 7000);
    deny(&serde_json::to_vec(&v["gate"]).unwrap(), NOW, 7000);
}
#[test]
fn same_bytes_reassessed_at_later_time() {
    assert_eq!(run(BYTES, NOW, 7000)["status"], "analyzed");
    deny(BYTES, "1970-01-01T00:00:09.001Z", 7000);
}
#[test]
fn consumer_error_fails_closed() {
    let v = wrapper::process_with_consumer(BYTES, NOW, 7000, TARGET, "synthetic-v1", |_| {
        Err("private-provider-text")
    });
    assert_eq!(v["reason"], "consumer_failed");
    assert_eq!(v["consumer_invoked"], true);
    assert!(!v.to_string().contains("private-provider-text"));
}
#[test]
fn consumer_panic_fails_closed() {
    let v = wrapper::process_with_consumer(BYTES, NOW, 7000, TARGET, "synthetic-v1", |_| {
        panic!("synthetic consumer failure")
    });
    assert_eq!(v["reason"], "consumer_failed");
    assert!(v["analysis"].is_null());
}
#[test]
fn invalid_consumer_result_fails_closed() {
    let v = wrapper::process_with_consumer(BYTES, NOW, 7000, TARGET, "synthetic-v1", |_| {
        Ok(json!({"status":"success"}))
    });
    assert_eq!(v["reason"], "invalid_consumer_result");
}
#[test]
fn original_bytes_unchanged() {
    let before = BYTES.to_vec();
    run(BYTES, NOW, 7000);
    assert_eq!(before, BYTES);
}
#[test]
fn arbitrary_command_field_is_never_executed() {
    let b = changed(|v| v["command"] = json!("arbitrary-program"));
    assert_eq!(deny(&b, NOW, 7000)["reason"], "integrity_mismatch");
}
#[test]
fn oversized_input_denied() {
    assert_eq!(
        deny(&vec![b' '; 1048577], NOW, 7000)["reason"],
        "file_size_limit"
    );
}
#[test]
fn input_reader_preserves_source() {
    let p = std::path::Path::new("tests/fixtures/observation_metadata/synthetic-1.json");
    assert_eq!(wrapper::read_input(p).unwrap(), BYTES);
    assert_eq!(std::fs::read(p).unwrap(), BYTES);
}
#[test]
fn zero_limit_and_invalid_time_denied() {
    deny(BYTES, NOW, 0);
    let v = deny(BYTES, "invalid-time", 7000);
    assert!(v["evaluated_at_utc"].is_null());
}
