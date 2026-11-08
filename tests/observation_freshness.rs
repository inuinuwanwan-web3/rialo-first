#[path = "../examples/support/observation_freshness.rs"]
mod freshness;
use serde_json::{Value, json};
const TARGET: &str = "11111111111111111111111111111111";
fn fixture() -> Value {
    serde_json::from_str(include_str!(
        "fixtures/observation_metadata/synthetic-1.json"
    ))
    .unwrap()
}
fn eval(v: &Value, now: &str, max: u64) -> Result<Value, &'static str> {
    freshness::evaluate(&serde_json::to_vec(v).unwrap(), now, max, TARGET)
}
#[test]
fn recent_absence_is_not_presence_or_permission() {
    let v = eval(&fixture(), "1970-01-01T00:00:09.000Z", 7000).unwrap();
    assert_eq!(v["freshness"], "fresh");
    assert_eq!(v["report_status"], "not_found");
    for k in [
        "account_existence_verified",
        "authenticity_verified",
        "action_authorized",
    ] {
        assert_eq!(v[k], false);
    }
}
#[test]
fn age_uses_completion_not_creation() {
    let v = eval(&fixture(), "1970-01-01T00:00:09.000Z", 6999).unwrap();
    assert_eq!(v["age_ms"], 7000);
    assert_eq!(v["freshness"], "stale");
}
#[test]
fn boundary_is_inclusive() {
    assert_eq!(
        eval(&fixture(), "1970-01-01T00:00:09.000Z", 7000).unwrap()["freshness"],
        "fresh"
    );
}
#[test]
fn future_record_is_unknown() {
    assert_eq!(
        eval(&fixture(), "1970-01-01T00:00:08.999Z", 10000).unwrap()["reason"],
        "future_timestamp"
    );
}
#[test]
fn legacy_without_metadata_is_unknown() {
    let mut v = fixture();
    for k in [
        "source",
        "record_created_at_utc",
        "observation_started_at_utc",
        "observation_completed_at_utc",
    ] {
        v.as_object_mut().unwrap().remove(k);
    }
    assert_eq!(
        eval(&v, "1970-01-01T00:00:09.000Z", 10000).unwrap()["freshness"],
        "unknown"
    );
}
#[test]
fn partial_metadata_is_rejected() {
    let mut v = fixture();
    v.as_object_mut().unwrap().remove("source");
    assert_eq!(
        eval(&v, "1970-01-01T00:00:09.000Z", 10000),
        Err("incomplete_observation_metadata")
    );
}
#[test]
fn wrong_target_is_rejected() {
    let mut v = fixture();
    v["data"]["address"] = json!("FAyTs54yLpZ4KRHot8dVpJaoJJAibwkfEi9ck3NjHVc6");
    assert_eq!(
        eval(&v, "1970-01-01T00:00:09.000Z", 10000),
        Err("target_mismatch")
    );
}
#[test]
fn zero_age_limit_is_rejected() {
    assert_eq!(
        eval(&fixture(), "1970-01-01T00:00:09.000Z", 0),
        Err("invalid_max_age")
    );
}
#[test]
fn invalid_policy_time_is_rejected() {
    assert_eq!(
        eval(&fixture(), "2026-02-30T00:00:00.000Z", 1000),
        Err("invalid_timestamp")
    );
}
#[test]
fn corrupt_metadata_order_is_rejected() {
    let mut v = fixture();
    v["observation_started_at_utc"] = json!("1970-01-01T00:00:03.000Z");
    assert_eq!(
        eval(&v, "1970-01-01T00:00:09.000Z", 1000),
        Err("invalid_observation_metadata")
    );
}
#[test]
fn wrong_source_is_rejected() {
    let mut v = fixture();
    v["source"]["rpc_method"] = json!("sendTransaction");
    assert_eq!(
        eval(&v, "1970-01-01T00:00:09.000Z", 1000),
        Err("invalid_observation_source")
    );
}
#[test]
fn rpc_error_is_unknown() {
    let mut v = fixture();
    v["status"] = json!("rpc_error");
    v["data"] = Value::Null;
    v["error"] = json!({"code":-1});
    assert_eq!(
        eval(&v, "1970-01-01T00:00:09.000Z", 1000).unwrap()["freshness"],
        "unknown"
    );
}
#[test]
fn validation_only_is_unknown() {
    let mut v = fixture();
    v["query_attempted"] = json!(false);
    assert_eq!(
        eval(&v, "1970-01-01T00:00:09.000Z", 1000).unwrap()["reason"],
        "not_completed_observation"
    );
}
#[test]
fn malformed_json_is_rejected() {
    assert_eq!(
        freshness::evaluate(b"{", "1970-01-01T00:00:09.000Z", 1000, TARGET),
        Err("invalid_json")
    );
}
#[test]
fn oversized_input_is_rejected() {
    assert_eq!(
        freshness::evaluate(
            &vec![b' '; 1048577],
            "1970-01-01T00:00:09.000Z",
            1000,
            TARGET
        ),
        Err("file_size_limit")
    );
}
#[test]
fn floating_numbers_are_rejected() {
    let mut v = fixture();
    v["context"]["slot"] = json!(1.1);
    assert_eq!(
        eval(&v, "1970-01-01T00:00:09.000Z", 1000),
        Err("invalid_number")
    );
}
#[test]
fn unsupported_schema_is_rejected() {
    let mut v = fixture();
    v["schema_version"] = json!("2.0");
    assert_eq!(
        eval(&v, "1970-01-01T00:00:09.000Z", 1000),
        Err("unsupported_schema")
    );
}
#[test]
fn invalid_target_is_rejected() {
    assert_eq!(
        freshness::evaluate(b"{}", "1970-01-01T00:00:09.000Z", 1000, "bad"),
        Err("invalid_target")
    );
}
