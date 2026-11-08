#[path = "../examples/support/agent_observation_gate.rs"]
mod gate;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
const TARGET: &str = "11111111111111111111111111111111";
const NOW: &str = "1970-01-01T00:00:09.000Z";
fn fixture() -> Value {
    serde_json::from_str(include_str!(
        "fixtures/observation_metadata/synthetic-1.json"
    ))
    .unwrap()
}
fn prepare(v: &Value, now: &str, max: u64) -> gate::Admission {
    gate::prepare(&serde_json::to_vec(v).unwrap(), now, max, TARGET)
}
fn deny(a: &gate::Admission) {
    assert!(a.latest_view().is_none());
    assert_eq!(a.envelope()["decision"], "deny_latest");
    assert_ne!(a.exit_code(), 0);
}
// Mock Agent integration: current-data branch has no raw-report fallback.
fn mock_latest_consumer(a: &gate::Admission) -> Option<String> {
    a.latest_view()
        .map(|v| v["report_status"].as_str().unwrap().to_string())
}
#[test]
fn fresh_absence_is_not_account_presence() {
    let a = prepare(&fixture(), NOW, 7000);
    assert_eq!(a.exit_code(), 0);
    assert_eq!(mock_latest_consumer(&a), Some("not_found".into()));
    for k in [
        "account_existence_verified",
        "source_trust_verified",
        "transaction_success_verified",
        "action_authorized",
    ] {
        assert_eq!(a.envelope()[k], false);
    }
}
#[test]
fn stale_denies_latest_branch() {
    let a = prepare(&fixture(), NOW, 6999);
    deny(&a);
    assert_eq!(a.exit_code(), 3);
    assert_eq!(a.envelope()["freshness"], "stale");
    assert_eq!(mock_latest_consumer(&a), None);
}
#[test]
fn missing_metadata_is_unknown_and_denied() {
    let mut v = fixture();
    for k in [
        "source",
        "record_created_at_utc",
        "observation_started_at_utc",
        "observation_completed_at_utc",
    ] {
        v.as_object_mut().unwrap().remove(k);
    }
    let a = prepare(&v, NOW, 7000);
    deny(&a);
    assert_eq!(a.envelope()["freshness"], "unknown");
}
#[test]
fn missing_report_timestamp_is_blocked() {
    let mut v = fixture();
    v.as_object_mut().unwrap().remove("timestamp_utc");
    let a = prepare(&v, NOW, 7000);
    deny(&a);
    assert_eq!(a.exit_code(), 2);
}
#[test]
fn missing_completion_is_blocked() {
    let mut v = fixture();
    v.as_object_mut()
        .unwrap()
        .remove("observation_completed_at_utc");
    deny(&prepare(&v, NOW, 7000));
}
#[test]
fn invalid_now_is_blocked() {
    let a = prepare(&fixture(), "2026-02-30T00:00:00.000Z", 7000);
    deny(&a);
    assert_eq!(a.envelope()["reason"], "invalid_timestamp");
}
#[test]
fn malformed_record_time_is_blocked() {
    let mut v = fixture();
    v["timestamp_utc"] = json!("yesterday");
    deny(&prepare(&v, NOW, 7000));
}
#[test]
fn future_time_never_reaches_consumer() {
    let a = prepare(&fixture(), "1970-01-01T00:00:08.999Z", 7000);
    deny(&a);
    assert_eq!(a.envelope()["reason"], "future_timestamp");
    assert_eq!(mock_latest_consumer(&a), None);
}
#[test]
fn reversed_observation_is_blocked() {
    let mut v = fixture();
    v["observation_started_at_utc"] = json!("1970-01-01T00:00:03.000Z");
    deny(&prepare(&v, NOW, 7000));
}
#[test]
fn exact_age_boundary_is_allowed() {
    assert!(prepare(&fixture(), NOW, 7000).latest_view().is_some());
    deny(&prepare(&fixture(), NOW, 6999));
}
#[test]
fn failed_acquisition_denies_latest() {
    let mut v = fixture();
    v["status"] = json!("timeout");
    v["data"] = Value::Null;
    v["error"] = json!({"code":"timeout"});
    let a = prepare(&v, NOW, 7000);
    deny(&a);
    assert_eq!(a.envelope()["reason"], "not_completed_observation");
}
#[test]
fn query_not_attempted_denies_latest() {
    let mut v = fixture();
    v["query_attempted"] = json!(false);
    deny(&prepare(&v, NOW, 7000));
}
#[test]
fn wrong_source_denies_latest() {
    let mut v = fixture();
    v["source"]["endpoint"] = json!("https://unapproved.invalid/");
    deny(&prepare(&v, NOW, 7000));
}
#[test]
fn missing_data_denies_latest() {
    let mut v = fixture();
    v.as_object_mut().unwrap().remove("data");
    deny(&prepare(&v, NOW, 7000));
}
#[test]
fn success_missing_account_metadata_denies_latest() {
    let mut v = fixture();
    v["status"] = json!("success");
    let a = prepare(&v, NOW, 7000);
    deny(&a);
    assert_eq!(a.envelope()["reason"], "missing_account_metadata");
}
#[test]
fn original_json_is_unchanged_and_bound_by_hash() {
    let original = include_bytes!("fixtures/observation_metadata/synthetic-1.json");
    let before = original.to_vec();
    let a = gate::prepare(original, NOW, 7000, TARGET);
    assert_eq!(original, &before[..]);
    assert_eq!(
        a.envelope()["source_report_sha256"],
        format!("{:x}", Sha256::digest(original))
    );
    assert_eq!(
        a.latest_view().unwrap()["source"]["rpc_method"],
        "getAccountInfo"
    );
}
#[test]
fn arbitrary_input_fields_are_not_forwarded() {
    let mut v = fixture();
    v["provider_note"] = json!("PRIVATE_TEST_SENTINEL");
    let a = prepare(&v, NOW, 7000);
    assert!(a.latest_view().is_some());
    assert!(!a.envelope().to_string().contains("PRIVATE_TEST_SENTINEL"));
}
#[test]
fn zero_limit_and_wrong_target_are_denied() {
    deny(&prepare(&fixture(), NOW, 0));
    let b = serde_json::to_vec(&fixture()).unwrap();
    deny(&gate::prepare(
        &b,
        NOW,
        7000,
        "FAyTs54yLpZ4KRHot8dVpJaoJJAibwkfEi9ck3NjHVc6",
    ));
}
#[test]
fn unsupported_network_is_denied() {
    let mut v = fixture();
    v["network"] = json!("testnet");
    deny(&prepare(&v, NOW, 7000));
}
#[test]
fn invalid_json_and_oversize_are_denied() {
    deny(&gate::prepare(b"{", NOW, 7000, TARGET));
    let a = gate::prepare(&vec![b' '; 1048577], NOW, 7000, TARGET);
    deny(&a);
    assert_eq!(a.envelope()["reason"], "file_size_limit");
}

#[test]
fn every_latest_decision_requires_fresh_evaluation() {
    let v = fixture();
    let first = prepare(&v, NOW, 7000);
    assert_eq!(mock_latest_consumer(&first), Some("not_found".into()));
    let later = prepare(&v, "1970-01-01T00:00:09.001Z", 7000);
    deny(&later);
    assert_eq!(mock_latest_consumer(&later), None);
}
