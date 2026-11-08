//! Fail-closed import for saved getAccountInfo wrappers; no time inference.
use rialo_cdk::rpc::types::Pubkey;
use rialo_first::readonly_report::{MAX_JSON_BYTES, SCHEMA_VERSION};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{fs::File, io::Read, path::Path, str::FromStr};
type R<T> = Result<T, &'static str>;
/// Only an explicit source assertion named observed_utc is accepted as observation time.
/// recorded_utc/started_utc/finished_utc and filesystem times never substitute for it.
pub fn convert(bytes: &[u8]) -> R<Value> {
    if bytes.len() > MAX_JSON_BYTES {
        return Err("input_size_limit");
    }
    super::offline_reports::depth(bytes)?;
    let source: Value = serde_json::from_slice(bytes).map_err(|_| "invalid_json")?;
    if !super::offline_reports::numbers(&source) {
        return Err("invalid_number");
    }
    let (saved, format) = if source.get("online").is_some() {
        (&source["online"], "account_development_online")
    } else {
        (&source, "account_online_wrapper")
    };
    if saved["rpc"] != "http://devnet.rialo.io:4100" || saved["result"]["network"] != "devnet" {
        return Err("network_mismatch");
    }
    if saved["method"] != "getAccountInfo" {
        return Err("unsupported_operation");
    }
    if saved["exit_code"] != 0 || saved.get("error") != Some(&Value::Null) {
        return Err("unsuccessful_capture");
    }
    let report = &saved["result"]["report"];
    if report["status"] != "not_found" || report.get("account") != Some(&Value::Null) {
        return Err("unsupported_or_inconsistent_status");
    }
    let address = report["address"].as_str().ok_or("missing_address")?;
    Pubkey::from_str(address).map_err(|_| "invalid_address")?;
    let slot = report["context"]["slot"].as_u64().ok_or("missing_slot")?;
    // Importing a timestamp assertion is not independent verification of its truth.
    let observed = saved
        .get("observed_utc")
        .and_then(Value::as_str)
        .ok_or("observation_timestamp_unavailable")?;
    if !super::offline_reports::timestamp(observed) {
        return Err("invalid_observed_timestamp");
    }
    let mut http = Value::Null;
    if let Some(receipt) = saved["result"].get("http_receipt") {
        if receipt["http_status"] != 200 || receipt["jsonrpc_version"] != "2.0" {
            return Err("invalid_http_receipt");
        }
        let body = receipt["body_bytes"]
            .as_u64()
            .ok_or("invalid_http_receipt")?;
        let limit = receipt["body_limit"]
            .as_u64()
            .ok_or("invalid_http_receipt")?;
        let id = receipt["request_id"]
            .as_u64()
            .ok_or("invalid_http_receipt")?;
        if limit == 0 || body > limit {
            return Err("invalid_http_receipt");
        }
        http = json!({"status":200,"jsonrpc_version":"2.0","body_bytes":body,"body_limit":limit,"request_id":id});
    }
    Ok(
        json!({"schema_version":SCHEMA_VERSION,"network":"devnet","operation":"account_lookup","timestamp_utc":observed,"status":"not_found","context":{"slot":slot},"data":{"address":address,"account":null},"error":null,"transport":"provided_data","http":http,"query_attempted":false,"verification":"not_asserted","import_provenance":{"source_sha256":format!("{:x}",Sha256::digest(bytes)),"source_format":format,"timestamp_source":"observed_utc","timestamp_meaning":"source_asserted_observation_time","rpc_performed":false}}),
    )
}
pub fn read(path: &str) -> R<Vec<u8>> {
    let p = Path::new(path);
    if p.extension().and_then(|s| s.to_str()) != Some("json")
        || p.components().any(|c| {
            let s = c.as_os_str().to_string_lossy().to_lowercase();
            [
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
        })
    {
        return Err("disallowed_input_path");
    }
    for ancestor in p.ancestors().filter(|a| !a.as_os_str().is_empty()) {
        let meta = std::fs::symlink_metadata(ancestor).map_err(|_| "read_failed")?;
        if meta.file_type().is_symlink() {
            return Err("regular_file_required");
        }
    }
    let meta = std::fs::symlink_metadata(p).map_err(|_| "read_failed")?;
    if !meta.is_file() {
        return Err("regular_file_required");
    }
    if meta.len() > MAX_JSON_BYTES as u64 {
        return Err("input_size_limit");
    }
    let f = File::open(p).map_err(|_| "read_failed")?;
    if !f.metadata().map_err(|_| "read_failed")?.is_file() {
        return Err("regular_file_required");
    }
    let mut bytes = vec![];
    f.take((MAX_JSON_BYTES + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|_| "read_failed")?;
    if bytes.len() > MAX_JSON_BYTES {
        return Err("input_size_limit");
    }
    Ok(bytes)
}
pub fn render(v: &Value) -> R<String> {
    super::offline_reports::render(v, true)
}
