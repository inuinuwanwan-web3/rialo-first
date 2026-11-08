//! Opt-in observation evidence. Times are local UTC wall-clock samples, not block time.
use super::{Network, Operation, Report, ReportError, utc_timestamp};
use serde::Serialize;
use std::time::SystemTime;
pub trait Clock {
    fn now(&self) -> SystemTime;
}
pub struct SystemClock;
impl Clock for SystemClock {
    fn now(&self) -> SystemTime {
        SystemTime::now()
    }
}
#[derive(Clone, Copy)]
pub enum Source {
    AccountSdk,
    AccountBounded,
    StatusSdk,
}
#[derive(Serialize)]
pub struct AcquisitionSource {
    kind: &'static str,
    endpoint: &'static str,
    rpc_method: &'static str,
    transport: &'static str,
}
impl Source {
    fn value(self) -> AcquisitionSource {
        let (method, transport) = match self {
            Self::AccountSdk => ("getAccountInfo", "sdk"),
            Self::AccountBounded => ("getAccountInfo", "bounded_http"),
            Self::StatusSdk => ("getSignatureStatuses", "sdk"),
        };
        AcquisitionSource {
            kind: "configured_rpc",
            endpoint: rialo_cdk::constants::URL_DEVNET,
            rpc_method: method,
            transport,
        }
    }
}
#[derive(Serialize)]
pub struct Metadata {
    observation_started_at_utc: Option<String>,
    observation_completed_at_utc: Option<String>,
    record_created_at_utc: String,
    source: AcquisitionSource,
}
pub struct Tracking {
    pub enabled: bool,
    pub source: Source,
    started: Option<SystemTime>,
    completed: Option<SystemTime>,
}
impl Tracking {
    pub fn new(enabled: bool, source: Source) -> Self {
        Self {
            enabled,
            source,
            started: None,
            completed: None,
        }
    }
    pub fn begin(&mut self, clock: &impl Clock) {
        if self.enabled {
            self.started = Some(clock.now());
        }
    }
    pub fn complete(&mut self, clock: &impl Clock) {
        if self.enabled {
            self.completed = Some(clock.now());
        }
    }
    pub fn decorate(
        &self,
        report: Result<Report, ReportError>,
        clock: &impl Clock,
    ) -> Result<Report, ReportError> {
        let mut report = report?;
        if !self.enabled {
            return Ok(report);
        }
        if !matches!(report.network, Network::Devnet)
            || !matches!(
                (self.source, &report.operation),
                (
                    Source::AccountSdk | Source::AccountBounded,
                    Operation::AccountLookup
                ) | (Source::StatusSdk, Operation::TransactionStatus)
            )
        {
            return Err(ReportError::InvalidData);
        }
        let created = clock.now();
        if self.completed.is_some() && self.started.is_none()
            || self.started.is_some_and(|t| t > created)
            || self.completed.is_some_and(|t| t > created)
            || self.started.zip(self.completed).is_some_and(|(a, b)| a > b)
        {
            return Err(ReportError::InvalidTimestamp);
        }
        let created_utc = utc_timestamp(created)?;
        let metadata = Metadata {
            observation_started_at_utc: self.started.map(utc_timestamp).transpose()?,
            observation_completed_at_utc: self.completed.map(utc_timestamp).transpose()?,
            record_created_at_utc: created_utc.clone(),
            source: self.source.value(),
        };
        report.timestamp_utc = created_utc;
        report.observation = Some(metadata);
        Ok(report)
    }
}
/// Strip just the new opt-in flag. Existing --json parsing remains unchanged.
pub fn split_flags(args: &[String]) -> Result<(Vec<String>, bool), ReportError> {
    let n = args
        .iter()
        .filter(|a| a.as_str() == "--observation-metadata")
        .count();
    if n > 1 || (n == 1 && !args.iter().any(|a| a == "--json")) {
        return Err(ReportError::InvalidData);
    }
    Ok((
        args.iter()
            .filter(|a| a.as_str() != "--observation-metadata")
            .cloned()
            .collect(),
        n == 1,
    ))
}
