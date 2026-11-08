//! Bounded stdin only. No file discovery, network, wallet or report writes.
#[path = "support/observation_freshness.rs"]
mod freshness;
use std::io::Read;
fn main() {
    if let Err(reason) = run() {
        println!(
            "{}",
            serde_json::json!({"freshness":"blocked","error":{"reason":reason}})
        );
        std::process::exit(2);
    }
}
fn run() -> Result<(), &'static str> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    if a.len() != 6 || a[0] != "--now" || a[2] != "--max-age-ms" || a[4] != "--target" {
        return Err("invalid_arguments");
    }
    let max = a[3].parse::<u64>().map_err(|_| "invalid_max_age")?;
    let mut bytes = vec![];
    std::io::stdin()
        .take(1048577)
        .read_to_end(&mut bytes)
        .map_err(|_| "read_failed")?;
    let v = freshness::evaluate(&bytes, &a[1], max, &a[5])?;
    println!("{v}");
    Ok(())
}
