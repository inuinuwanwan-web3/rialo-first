//! Offline freshness only. No authenticity, account existence, SLO or action authorization.
#[allow(dead_code)]
#[path = "../../src/offline_reports/mod.rs"]
mod analysis;
use rialo_cdk::rpc::types::Pubkey;
use rialo_first::readonly_report::MAX_JSON_BYTES;
use serde_json::{Value, json};
use std::str::FromStr;

pub fn evaluate(
    bytes: &[u8],
    now: &str,
    max_age_ms: u64,
    target: &str,
) -> Result<Value, &'static str> {
    if max_age_ms == 0 {
        return Err("invalid_max_age");
    }
    Pubkey::from_str(target).map_err(|_| "invalid_target")?;
    let now_ms = analysis::timestamp_millis(now)?;
    if bytes.len() > MAX_JSON_BYTES {
        return Err("file_size_limit");
    }
    let v = analysis::parse(bytes)?;
    if v["network"] != "devnet" || v["operation"] != "account_lookup" {
        return Err("unsupported_report_scope");
    }
    let mut out = json!({"freshness_schema_version":"1.0","freshness":"unknown","reason":"missing_observation_metadata",
        "report_status":v["status"],"evaluated_at_utc":now,"max_age_ms":max_age_ms,"age_ms":null,
        "account_existence_verified":false,"authenticity_verified":false,"action_authorized":false});
    // Errors/validation-only reports are never treated as recent successful observations.
    if !["success", "not_found"].contains(&v["status"].as_str().unwrap_or(""))
        || v["query_attempted"] != true
    {
        out["reason"] = json!("not_completed_observation");
        return Ok(out);
    }
    if v["data"]["address"] != target {
        return Err("target_mismatch");
    }
    let Some(end) = v["observation_completed_at_utc"].as_str() else {
        return Ok(out);
    };
    // Existing parser checks complete metadata, calendar dates, start/end/creation order and source.
    let created = analysis::timestamp_millis(
        v["record_created_at_utc"]
            .as_str()
            .ok_or("invalid_observation_metadata")?,
    )?;
    let end_ms = analysis::timestamp_millis(end)?;
    if created > now_ms || end_ms > now_ms {
        out["reason"] = json!("future_timestamp");
        return Ok(out);
    }
    let age = now_ms - end_ms;
    out["age_ms"] = json!(age);
    out["observation_completed_at_utc"] = json!(end);
    out["freshness"] = json!(if age <= max_age_ms { "fresh" } else { "stale" });
    out["reason"] = json!(if age <= max_age_ms {
        "within_explicit_age_limit"
    } else {
        "age_limit_exceeded"
    });
    Ok(out)
}
