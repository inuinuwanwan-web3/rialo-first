//! Bounded synthetic CLI stdout on stdin -> atomic explicit fixture store -> existing wrapper/analyzer.
#[path = "support/safe_observation_save.rs"]
mod store;
use std::io::Read;
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    if a.len() != 10
        || a[0] != "--destination"
        || a[2] != "--now"
        || a[4] != "--max-age-ms"
        || a[6] != "--target"
        || a[8] != "--fixture-policy"
    {
        println!(
            "{}",
            serde_json::json!({"status":"rejected","reason":"invalid_arguments","consumer_invoked":false})
        );
        std::process::exit(2);
    }
    let max = match a[5].parse::<u64>() {
        Ok(v) => v,
        Err(_) => {
            println!(
                "{}",
                serde_json::json!({"status":"rejected","reason":"invalid_max_age","consumer_invoked":false})
            );
            std::process::exit(2);
        }
    };
    let mut bytes = vec![];
    if std::io::stdin()
        .take(1048577)
        .read_to_end(&mut bytes)
        .is_err()
    {
        println!(
            "{}",
            serde_json::json!({"status":"rejected","reason":"read_failed","consumer_invoked":false})
        );
        std::process::exit(2);
    }
    let result = store::save(
        &bytes,
        std::path::Path::new(&a[1]),
        &a[3],
        max,
        &a[7],
        &a[9],
    );
    println!("{result}");
    std::process::exit(if result["status"] == "analyzed" {
        0
    } else if result["status"] == "duplicate_skipped" {
        3
    } else {
        2
    });
}
