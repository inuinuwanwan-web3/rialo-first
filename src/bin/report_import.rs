//! Explicit, offline-only import of one public saved legacy account report.
#[path = "../offline_reports/legacy_import.rs"]
mod legacy_import;
#[allow(dead_code)]
#[path = "../offline_reports/mod.rs"]
mod offline_reports;
fn main() {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args == ["--help"] {
        println!(
            "report_import --input PUBLIC_REPORT.json (offline; max input/output 1MiB; requires explicit observed_utc; never substitutes recorded/finished time)"
        );
        return;
    }
    if args.len() != 2 || args[0] != "--input" {
        fail("invalid_arguments");
    }
    match legacy_import::read(&args[1])
        .and_then(|b| legacy_import::convert(&b))
        .and_then(|v| legacy_import::render(&v))
    {
        Ok(s) => println!("{s}"),
        Err(e) => fail(e),
    }
}
fn fail(reason: &str) -> ! {
    println!(
        "{}",
        serde_json::json!({"status":"blocked","error":{"reason":reason}})
    );
    std::process::exit(2)
}
