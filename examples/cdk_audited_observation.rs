//! Offline synthetic fixture run/inspection only. Never starts producer or Agent.
#[path = "support/audited_observation_save.rs"]
mod audited;
use std::io::Read;
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let out = if a.len() == 7
        && a[0] == "inspect"
        && a[1] == "--store"
        && a[3] == "--now"
        && a[5] == "--max-age-ms"
    {
        match a[6].parse::<u64>() {
            Ok(n) => audited::inspect(std::path::Path::new(&a[2]), &a[4], n),
            Err(_) => reject("invalid_max_age"),
        }
    } else if a.len() == 13
        && a[0] == "run"
        && a[1] == "--store"
        && a[3] == "--run-id"
        && a[5] == "--now"
        && a[7] == "--max-age-ms"
        && a[9] == "--target"
        && a[11] == "--fixture-policy"
    {
        let mut b = vec![];
        let n = a[8].parse::<u64>();
        if n.is_err() || std::io::stdin().take(1048577).read_to_end(&mut b).is_err() {
            reject("invalid_input")
        } else {
            audited::run(
                &b,
                std::path::Path::new(&a[2]),
                &a[4],
                &a[6],
                n.unwrap(),
                &a[10],
                &a[12],
            )
        }
    } else {
        reject("invalid_arguments")
    };
    println!("{out}");
    if !["complete", "inspected"].contains(&out["status"].as_str().unwrap_or("")) {
        std::process::exit(2);
    }
}

fn reject(reason: &str) -> serde_json::Value {
    serde_json::json!({"status":"rejected","reason":reason,"production_use_allowed":false,"source_authentication":"UNVERIFIED","consumer_invoked":false,"action_authorized":false})
}
