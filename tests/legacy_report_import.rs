#[path = "../src/offline_reports/legacy_import.rs"]
mod legacy_import;
#[allow(dead_code)]
#[path = "../src/offline_reports/mod.rs"]
mod offline_reports;
use serde_json::{Value, json};
fn sample() -> Value {
    json!({"rpc":"http://devnet.rialo.io:4100","method":"getAccountInfo","observed_utc":"2026-11-01T00:00:00.000Z","exit_code":0,"error":null,"result":{"network":"devnet","report":{"address":"11111111111111111111111111111111","status":"not_found","account":null,"context":{"slot":7}}}})
}
fn convert(v: &Value) -> Result<Value, &'static str> {
    legacy_import::convert(&serde_json::to_vec(v).unwrap())
}
#[test]
fn normal_synthetic_observation() {
    let v = convert(&sample()).unwrap();
    assert_eq!(v["schema_version"], "1.0");
    assert_eq!(v["context"]["slot"], 7);
    assert_eq!(v["timestamp_utc"], sample()["observed_utc"]);
    assert_eq!(v["query_attempted"], false);
    assert_eq!(v["import_provenance"]["timestamp_source"], "observed_utc");
    assert_eq!(
        v["import_provenance"]["source_sha256"]
            .as_str()
            .unwrap()
            .len(),
        64
    );
}
#[test]
fn nested_online() {
    let v = convert(&json!({"online":sample()})).unwrap();
    assert_eq!(
        v["import_provenance"]["source_format"],
        "account_development_online"
    );
}
#[test]
fn no_recorded_time_substitution() {
    let mut v = sample();
    v.as_object_mut().unwrap().remove("observed_utc");
    v["recorded_utc"] = json!("2026-11-01T00:00:00.000Z");
    v["finished_utc"] = v["recorded_utc"].clone();
    assert_eq!(
        convert(&v).unwrap_err(),
        "observation_timestamp_unavailable"
    );
}
#[test]
fn missing_data() {
    let mut v = sample();
    v["result"]["report"]["context"]
        .as_object_mut()
        .unwrap()
        .remove("slot");
    assert_eq!(convert(&v).unwrap_err(), "missing_slot");
}
#[test]
fn invalid_json() {
    assert_eq!(legacy_import::convert(b"{").unwrap_err(), "invalid_json");
}
#[test]
fn invalid_date() {
    let mut v = sample();
    v["observed_utc"] = json!("2026-02-30T00:00:00.000Z");
    assert_eq!(convert(&v).unwrap_err(), "invalid_observed_timestamp");
}
#[test]
fn precision_not_rounded() {
    let mut v = sample();
    v["observed_utc"] = json!("2026-11-01T00:00:00.000001+00:00");
    assert_eq!(convert(&v).unwrap_err(), "invalid_observed_timestamp");
}
#[test]
fn status_mismatch() {
    let mut v = sample();
    v["result"]["report"]["status"] = json!("present");
    assert_eq!(
        convert(&v).unwrap_err(),
        "unsupported_or_inconsistent_status"
    );
}
#[test]
fn missing_explicit_null() {
    let mut v = sample();
    v["result"]["report"]
        .as_object_mut()
        .unwrap()
        .remove("account");
    assert!(convert(&v).is_err());
}
#[test]
fn network_mismatch() {
    let mut v = sample();
    v["result"]["network"] = json!("testnet");
    assert_eq!(convert(&v).unwrap_err(), "network_mismatch");
}
#[test]
fn input_limit() {
    assert_eq!(
        legacy_import::convert(&vec![b' '; 1048577]).unwrap_err(),
        "input_size_limit"
    );
}
#[test]
fn output_limit() {
    assert_eq!(
        legacy_import::render(&json!({"x":"x".repeat(1048576)})).unwrap_err(),
        "output_size_limit"
    );
}
#[test]
fn no_freeform_data_leak() {
    let mut v = sample();
    v["provider_message"] = json!("private arbitrary text");
    let out = legacy_import::render(&convert(&v).unwrap()).unwrap();
    assert!(!out.contains("private arbitrary text"));
}
#[test]
fn unsafe_path_before_read() {
    assert_eq!(
        legacy_import::read("/tmp/wallet.json").unwrap_err(),
        "disallowed_input_path"
    );
}
#[test]
fn invalid_receipt() {
    let mut v = sample();
    v["result"]["http_receipt"] = json!({"http_status":500,"jsonrpc_version":"2.0"});
    assert_eq!(convert(&v).unwrap_err(), "invalid_http_receipt");
}
#[test]
fn source_immutable_and_comparison_compatible() {
    use sha2::{Digest, Sha256};
    let folder = std::env::temp_dir().join(format!("rialo-import-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let p = folder.join("source.json");
    let bytes = serde_json::to_vec(&sample()).unwrap();
    std::fs::write(&p, &bytes).unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_report_import"))
        .args(["--input", p.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(output.status.success());
    assert!(output.stderr.is_empty());
    assert_eq!(
        Sha256::digest(std::fs::read(&p).unwrap()),
        Sha256::digest(&bytes)
    );
    let converted = folder.join("converted.json");
    std::fs::write(&converted, &output.stdout).unwrap();
    let mut other = convert(&sample()).unwrap();
    other["timestamp_utc"] = json!("2026-11-02T00:00:00.000Z");
    other["context"]["slot"] = json!(8);
    let later = folder.join("later.json");
    std::fs::write(&later, serde_json::to_vec(&other).unwrap()).unwrap();
    let r = std::process::Command::new(env!("CARGO_BIN_EXE_report_analysis"))
        .args([
            "--json",
            converted.to_str().unwrap(),
            later.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(r.status.success());
    let v: Value = serde_json::from_slice(&r.stdout).unwrap();
    assert_eq!(v["comparisons"][0]["after"]["context_slot"], 8);
    std::fs::remove_dir_all(folder).unwrap();
}
