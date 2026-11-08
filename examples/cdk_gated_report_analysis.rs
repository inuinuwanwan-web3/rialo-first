//! Single local report -> fixture/source/integrity/freshness gate -> existing offline analyzer.
#[path = "support/gated_report_analysis.rs"]
mod wrapper;
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let out = if a.len() != 10
        || a[0] != "--input"
        || a[2] != "--now"
        || a[4] != "--max-age-ms"
        || a[6] != "--target"
        || a[8] != "--fixture-policy"
    {
        wrapper::denied("", "invalid_arguments", false)
    } else {
        match a[5].parse::<u64>() {
            Err(_) => wrapper::denied(&a[3], "invalid_max_age", false),
            Ok(max) => match wrapper::read_input(std::path::Path::new(&a[1])) {
                Err(e) => wrapper::denied(&a[3], e, false),
                Ok(bytes) => wrapper::process(&bytes, &a[3], max, &a[7], &a[9]),
            },
        }
    };
    println!("{out}");
    if out["status"] != "analyzed" {
        std::process::exit(2);
    }
}
