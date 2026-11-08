//! Offline consumer boundary only; no live Agent, HTTP, clock discovery or actions.
#[path = "observation_freshness.rs"]
mod freshness;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

pub struct Admission {
    envelope: Value,
}
impl Admission {
    /// A consumer requiring current data must use this accessor, never the raw input.
    pub fn latest_view(&self) -> Option<&Value> {
        self.envelope
            .get("latest_observation")
            .filter(|v| !v.is_null())
    }
    pub fn envelope(&self) -> &Value {
        &self.envelope
    }
    pub fn exit_code(&self) -> i32 {
        if self.latest_view().is_some() {
            0
        } else if self.envelope["freshness"] == "blocked" {
            2
        } else {
            3
        }
    }
}
pub fn prepare(bytes: &[u8], now: &str, max_age_ms: u64, target: &str) -> Admission {
    // Never hash/process an unbounded caller buffer. stdin is independently bounded.
    if bytes.len() > 1048576 {
        return blocked("file_size_limit");
    }
    let evidence = match freshness::evaluate(bytes, now, max_age_ms, target) {
        Ok(v) => v,
        Err(reason) => return blocked(reason),
    };
    let allow = evidence["freshness"] == "fresh";
    let mut envelope = json!({"agent_gate_schema_version":"1.0","decision":if allow {"allow_latest_by_freshness"} else {"deny_latest"},
        "freshness":evidence["freshness"],"reason":evidence["reason"],"freshness_evidence":evidence,
        "source_report_sha256":format!("{:x}",Sha256::digest(bytes)),"latest_observation":null,
        "source_trust_verified":false,"account_existence_verified":false,"transaction_success_verified":false,"action_authorized":false});
    if allow {
        // evaluate validated this very byte slice. Project only known public fields;
        // never echo arbitrary report fields, provider text, or account payload bytes.
        let v: Value = match serde_json::from_slice(bytes) {
            Ok(v) => v,
            Err(_) => return blocked("invalid_json"),
        };
        if v["status"] == "success" && !v["data"]["account"].is_object() {
            return blocked("missing_account_metadata");
        }
        envelope["latest_observation"] = json!({"network":"devnet","operation":"account_lookup","address":target,
            "report_status":v["status"],"context_slot":v["context"]["slot"],
            "observation_completed_at_utc":v["observation_completed_at_utc"],
            "source":{"kind":"configured_rpc","endpoint":"http://devnet.rialo.io:4100",
                "rpc_method":"getAccountInfo","transport":v["source"]["transport"]}});
    }
    Admission { envelope }
}
pub fn blocked(reason: &'static str) -> Admission {
    Admission {
        envelope: json!({"agent_gate_schema_version":"1.0","decision":"deny_latest","freshness":"blocked","reason":reason,
        "latest_observation":null,"source_trust_verified":false,"account_existence_verified":false,"transaction_success_verified":false,"action_authorized":false}),
    }
}
