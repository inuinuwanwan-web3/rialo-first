//! Offline stdin adapter. Denial exits nonzero, including valid stale/unknown input.
#[path = "support/agent_observation_gate.rs"]
mod gate;
use std::io::Read;
fn main() {
    let admission = run();
    println!("{}", admission.envelope());
    std::process::exit(admission.exit_code());
}
fn run() -> gate::Admission {
    let a: Vec<String> = std::env::args().skip(1).collect();
    if a.len() != 6 || a[0] != "--now" || a[2] != "--max-age-ms" || a[4] != "--target" {
        return gate::blocked("invalid_arguments");
    }
    let max = match a[3].parse::<u64>() {
        Ok(v) => v,
        Err(_) => return gate::blocked("invalid_max_age"),
    };
    let mut bytes = vec![];
    if std::io::stdin()
        .take(1048577)
        .read_to_end(&mut bytes)
        .is_err()
    {
        return gate::blocked("read_failed");
    }
    gate::prepare(&bytes, &a[1], max, &a[5])
}
