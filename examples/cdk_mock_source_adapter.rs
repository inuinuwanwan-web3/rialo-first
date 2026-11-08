//! Offline synthetic producer scenarios only. No arbitrary URL, credential or command arguments.
#[path = "support/mock_source_adapter.rs"]
mod adapter;
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let out = if a.len() == 12
        && a[0] == "--store"
        && a[2] == "--run-id"
        && a[4] == "--scenario"
        && a[6] == "--now"
        && a[8] == "--max-age-ms"
        && a[10] == "--target"
    {
        let scenario = match a[5].as_str() {
            "registered" => Some(adapter::Scenario::Registered),
            "registered-second" => Some(adapter::Scenario::RegisteredSecond),
            "unknown-source" => Some(adapter::Scenario::UnknownSource),
            "auth-failed" => Some(adapter::Scenario::AuthFailure),
            "auth-unknown" => Some(adapter::Scenario::AuthUnknown),
            "tampered" => Some(adapter::Scenario::Tampered),
            "malformed" => Some(adapter::Scenario::Malformed),
            "unknown-freshness" => Some(adapter::Scenario::UnknownFreshness),
            "self-claimed-auth" => Some(adapter::Scenario::SelfClaimedAuth),
            _ => None,
        };
        match (scenario, a[9].parse::<u64>()) {
            (Some(s), Ok(n)) => adapter::MockAdapter::registered_fixture().run(
                &adapter::produce(s, 1),
                std::path::Path::new(&a[1]),
                &a[3],
                &a[7],
                n,
                &a[11],
            ),
            _ => rejected(),
        }
    } else {
        rejected()
    };
    println!("{out}");
    if out["status"] != "complete" {
        std::process::exit(2);
    }
}
fn rejected() -> serde_json::Value {
    serde_json::json!({"status":"rejected","reason":"invalid_arguments","adapter_scope":"OFFLINE_MOCK_ONLY","source_authentication":"UNVERIFIED","real_authentication_verified":false,"production_use_allowed":false,"consumer_invoked":false})
}
