//! Opt-in account read. No credentials, raw Data output, retries, or persistence.
use common::observation::{Source, SystemClock, Tracking};
use rialo_cdk::{constants::URL_DEVNET, rpc::HttpRpcClient};
use rialo_first::account_readonly::{self, AccountError};
use rialo_first::bounded_http::{self, BoundedHttp, Limits};
use rialo_first::readonly_report::{
    self as common, Failure, Network, Operation, Report, Transport,
};
use std::time::SystemTime;

#[tokio::main]
async fn main() {
    let raw: Vec<String> = std::env::args().skip(1).collect();
    let unified = raw.iter().any(|a| a == "--json");
    let mut tracking = Tracking::new(
        raw.iter().any(|a| a == "--observation-metadata"),
        Source::AccountSdk,
    );
    let stripped = match common::observation::split_flags(&raw) {
        Ok((args, _)) => args,
        Err(_) => {
            emit(
                Report::failure(
                    Network::Devnet,
                    Operation::AccountLookup,
                    Failure::blocked(),
                    Transport::ProvidedData,
                    false,
                    SystemTime::now(),
                ),
                &tracking,
            );
            std::process::exit(2);
        }
    };
    let args = match common::split_json(&stripped) {
        Ok((args, _)) => args,
        Err(_) => fail_mode(
            AccountError::InvalidInput,
            2,
            unified,
            Transport::ProvidedData,
            &tracking,
        ),
    };
    if (args.is_empty() && !unified) || args == ["--help"] {
        println!(
            "DevNet public account: --address PUBLIC_KEY [--timeout-secs 1..30] [--execute] [--bounded-http [--single-request] [--max-body-bytes 1..8388608]] [--json [--observation-metadata]]\nDefault: input validation only; SDK transport. --bounded-http selects capped streaming (default 1MiB), compression/redirects/retries disabled. --single-request requires bounded HTTP and caps one attempt, body at 1MiB and timeout at 10s. Raw Data is never printed; slice request capped at 4096 bytes."
        );
        return;
    }
    let mode = if args.iter().any(|a| a == "--bounded-http") {
        Transport::BoundedHttp
    } else {
        Transport::Sdk
    };
    tracking.source = if matches!(mode, Transport::BoundedHttp) {
        Source::AccountBounded
    } else {
        Source::AccountSdk
    };
    let (options, selection) = match bounded_http::parse_cli(&args) {
        Ok(options) => options,
        Err(error) => fail_mode(error, 2, unified, mode, &tracking),
    };
    if !options.execute {
        if unified {
            emit(
                Report::unverified(
                    Network::Devnet,
                    Operation::AccountLookup,
                    mode,
                    SystemTime::now(),
                ),
                &tracking,
            );
            return;
        }
        if selection.bounded {
            println!(
                "{}",
                serde_json::json!({"network":"devnet","rpc":URL_DEVNET,"executed":false,"transport":"bounded_http","max_body_bytes":selection.body_bytes})
            );
            return;
        }
        println!(
            "{}",
            serde_json::json!({"network":"devnet","rpc":URL_DEVNET,"executed":false})
        );
        return;
    }
    tracking.begin(&SystemClock);
    let (result, receipt) = if selection.bounded {
        let mut limits = Limits {
            body_bytes: selection.body_bytes,
            total: options.timeout,
            ..Limits::default()
        };
        limits.connect = limits.connect.min(options.timeout);
        limits.read = limits.read.min(options.timeout);
        let constructed = if selection.single_request {
            BoundedHttp::single_request_devnet(limits)
        } else {
            BoundedHttp::devnet(limits)
        };
        let rpc = match constructed {
            Ok(rpc) => rpc,
            Err(error) => fail_mode(error, 1, unified, mode, &tracking),
        };
        let result = account_readonly::query(&rpc, &options.address, options.timeout).await;
        (result, rpc.receipt())
    } else {
        let rpc = HttpRpcClient::new(URL_DEVNET.to_string());
        (
            account_readonly::query(&rpc, &options.address, options.timeout).await,
            None,
        )
    };
    tracking.complete(&SystemClock);
    match result {
        Ok(observation) => {
            if unified {
                if !emit(
                    Report::account(
                        Network::Devnet,
                        &observation.report,
                        receipt.as_ref(),
                        mode,
                        SystemTime::now(),
                    ),
                    &tracking,
                ) {
                    std::process::exit(1);
                }
                return;
            }
            if let Some(receipt) = receipt {
                println!(
                    "{}",
                    serde_json::json!({"network":"devnet","rpc":URL_DEVNET,"report":observation.report,"http_receipt":receipt})
                );
            } else {
                println!(
                    "{}",
                    serde_json::json!({"network":"devnet","rpc":URL_DEVNET,"report":observation.report})
                );
            }
        }
        Err(error) => fail_mode(error, 1, unified, mode, &tracking),
    }
}
fn fail_mode(
    error: AccountError,
    code: i32,
    unified: bool,
    mode: Transport,
    tracking: &Tracking,
) -> ! {
    if unified {
        emit(
            Report::failure(
                Network::Devnet,
                Operation::AccountLookup,
                Failure::account(&error),
                mode,
                code != 2,
                SystemTime::now(),
            ),
            &tracking,
        );
        std::process::exit(code);
    }
    eprintln!("{}", serde_json::json!({"error":error}));
    std::process::exit(code);
}
fn emit(report: Result<Report, common::ReportError>, tracking: &Tracking) -> bool {
    let report = tracking.decorate(report, &SystemClock);
    let output = common::finish(report, Network::Devnet, Operation::AccountLookup);
    println!("{}", output.stdout);
    !output.failed
}
