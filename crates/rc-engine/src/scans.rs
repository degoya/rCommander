//! The virus check's side of the engine (RC-130-63): the one question whether it is switched on
//! ([`Engine::scan_enabled`]), which scanner is asked, and what a person's trial of it showed.
//!
//! Off as delivered. While it is off no scanner is made, so nothing is loaded, looked for or
//! contacted; switching it on contacts none either. Switching it off ends every check and a
//! running trial at once.

mod after;
mod report;

use std::{
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

use async_trait::async_trait;
use rc_ops::{ScannerTrial, Scans};
use rc_scan::{Info, Reason, Sample, Scanned, Scanner, test_pattern};
use rc_vfs::VfsPath;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::watch;

pub(crate) use after::without_persons_files;
pub(crate) use report::report_text;

use crate::{
    Engine, EngineError,
    settings::{
        DEFAULT_SCAN_MAX_FILE_MIB, SCAN_CLAMD_ADDRESS_KEY, SCAN_ENABLED_KEY, SCAN_MAX_FILE_KEY,
        stored_setting,
    },
};

/// Why a command of the virus check did nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ScanError {
    /// The person has not switched it on, or has switched it off.
    #[error("the virus check is switched off in the settings (scan.enabled); nothing was checked")]
    Off,
    /// An agent named a place that is not on this computer.
    #[error("over MCP only files on this computer's drives are checked for viruses")]
    LocalOnly,
    /// The job is no virus check, or has not finished.
    #[error("this job has no report of a virus check")]
    NoReport,
    /// The report's file is there already; it stays as it is.
    #[error("a file of this name exists already; the report was not saved")]
    ReportExists,
    /// The report was to be saved somewhere else than on this computer.
    #[error("the report of a virus check is saved on this computer's drives only")]
    ReportNotLocal,
}

impl ScanError {
    /// Every code, in declaration order.
    pub const ALL_CODES: &[&str] = &[
        "scan_off",
        "scan_local_only",
        "scan_no_report",
        "scan_report_exists",
        "scan_report_not_local",
    ];

    /// The stable code.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::Off => "scan_off",
            Self::LocalOnly => "scan_local_only",
            Self::NoReport => "scan_no_report",
            Self::ReportExists => "scan_report_exists",
            Self::ReportNotLocal => "scan_report_not_local",
        }
    }
}

impl From<ScanError> for EngineError {
    fn from(error: ScanError) -> Self {
        Self::Scan(error)
    }
}

/// What a `scan.*` command of the window answers; `scan.files` answers its job.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "result", rename_all = "snake_case")]
pub enum ScanOutcome {
    /// After `scan.test_scanner`.
    Tested(ScannerTest),
    /// After `scan.save_report`.
    ReportSaved { path: VfsPath },
}

/// What a person's trial of the scanner showed: a result, or the reason there is none.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScannerTest {
    /// The scanner that was asked; `None` where none is there.
    pub scanner: Option<Info>,
    /// Kept until rCommander ends, the switch or the scanner's address changes; it stands in every
    /// report until then.
    pub trial: Option<ScannerTrial>,
    /// Why there is no result.
    pub reason: Option<Reason>,
}

/// What the engine keeps of the virus check between two calls.
#[derive(Default)]
struct Desk {
    /// Counts the changes of the switch and of the address: what began in an earlier round has no
    /// say in this one.
    round: u64,
    trial: Option<ScannerTrial>,
}

/// The virus check's place in the engine.
pub(crate) struct ScanDesk {
    desk: watch::Sender<Desk>,
    /// A test's scanner, asked instead of this computer's.
    #[cfg(any(test, feature = "test-support"))]
    fake: std::sync::OnceLock<Arc<dyn Scanner>>,
}

impl Default for ScanDesk {
    fn default() -> Self {
        Self {
            desk: watch::Sender::new(Desk::default()),
            #[cfg(any(test, feature = "test-support"))]
            fake: std::sync::OnceLock::new(),
        }
    }
}

/// The queue's way to the switch and the scanner. It holds the engine weakly, as the hooks of
/// `transfers.rs` do.
pub(crate) struct ScanHooks(pub(crate) std::sync::Weak<crate::Inner>);

impl ScanHooks {
    fn engine(&self) -> Option<Engine> {
        self.0.upgrade().map(|inner| Engine { inner })
    }
}

#[async_trait]
impl Scans for ScanHooks {
    async fn enabled(&self) -> bool {
        match self.engine() {
            Some(engine) => engine.scan_enabled().await,
            None => false,
        }
    }

    async fn scanner(&self) -> Arc<dyn Scanner> {
        match self.engine() {
            Some(engine) => engine.scanner().await,
            None => Arc::new(NoScanner),
        }
    }

    fn trial(&self) -> Option<ScannerTrial> {
        self.engine()
            .and_then(|engine| engine.inner.scans.desk.borrow().trial)
    }
}

/// The scanner of an engine that has ended, and of a system rCommander knows none for.
struct NoScanner;

#[async_trait]
impl Scanner for NoScanner {
    async fn info(&self) -> Result<Info, Reason> {
        Err(Reason::NoScanner)
    }

    async fn scan(&self, _: Sample) -> Scanned {
        Scanned::Unchecked(Reason::NoScanner)
    }
}

/// This system's scanner for contents up to `max_bytes`. Making one contacts nothing.
#[cfg(windows)]
fn system_scanner(_: &str, max_bytes: u64) -> Arc<dyn Scanner> {
    let app = concat!("rCommander ", env!("CARGO_PKG_VERSION"));
    Arc::new(rc_scan::Amsi::new(app, max_bytes))
}

/// This system's scanner for contents up to `max_bytes`: ClamAV's clamd at `address`, or where its
/// configuration says when that is empty. Making one contacts nothing.
#[cfg(unix)]
fn system_scanner(address: &str, max_bytes: u64) -> Arc<dyn Scanner> {
    // The schema let only an address through; another one is none.
    Arc::new(rc_scan::Clamd::new(address.parse().ok(), max_bytes))
}

#[cfg(not(any(windows, unix)))]
fn system_scanner(_: &str, _: u64) -> Arc<dyn Scanner> {
    Arc::new(NoScanner)
}

impl Engine {
    /// Whether a person has switched the virus check on (`scan.enabled`): the one question every
    /// place asks - commands, MCP, menus, the checks after unpacking and downloading. Off as
    /// delivered, without a database and where the value cannot be read.
    pub async fn scan_enabled(&self) -> bool {
        self.setting_on(SCAN_ENABLED_KEY).await
    }

    /// Refuses with `scan_off` while the virus check is off.
    pub(crate) async fn refuse_scan_off(&self) -> Result<(), ScanError> {
        if self.scan_enabled().await {
            Ok(())
        } else {
            Err(ScanError::Off)
        }
    }

    /// The scanner to ask, with the settings of this moment. Only called while the virus check is
    /// on.
    pub(crate) async fn scanner(&self) -> Arc<dyn Scanner> {
        #[cfg(any(test, feature = "test-support"))]
        if let Some(fake) = self.inner.scans.fake.get() {
            return Arc::clone(fake);
        }
        let max_mib = self
            .scan_setting(SCAN_MAX_FILE_KEY)
            .await
            .and_then(|value| value.as_u64())
            .unwrap_or(DEFAULT_SCAN_MAX_FILE_MIB.unsigned_abs());
        let address = self.scan_setting(SCAN_CLAMD_ADDRESS_KEY).await;
        let address = address.as_ref().and_then(Value::as_str).unwrap_or_default();
        system_scanner(address, max_mib * 1024 * 1024)
    }

    async fn scan_setting(&self, key: &str) -> Option<Value> {
        stored_setting(self.db().ok()?, key).await
    }

    /// Asks `scanner` instead of this computer's from now on. The first one stays.
    #[cfg(any(test, feature = "test-support"))]
    pub fn use_scanner(&self, scanner: Arc<dyn Scanner>) -> bool {
        self.inner.scans.fake.set(scanner).is_ok()
    }

    /// `scan.enabled` or `scan.clamd_address` was stored: a trial no longer holds, a running one
    /// ends, and switched off every check ends too.
    pub(crate) async fn scan_setting_changed(&self) {
        self.inner.scans.desk.send_modify(|desk| {
            desk.round += 1;
            desk.trial = None;
        });
        if !self.scan_enabled().await {
            self.inner.ops.stop_scans();
        }
    }

    /// Tries the scanner once with the harmless test pattern and with a harmless text, both from
    /// memory. Only a person's command comes here: the virus protection reports the pattern.
    ///
    /// # Errors
    ///
    /// The virus check is off, or was switched off meanwhile.
    pub(crate) async fn try_scanner(&self) -> Result<ScannerTest, ScanError> {
        let desk = &self.inner.scans.desk;
        loop {
            // The round before the switch: a change after that ends the trial below.
            let mut rounds = desk.subscribe();
            let round = rounds.borrow().round;
            self.refuse_scan_off().await?;
            let scanner = self.scanner().await;
            let changed = async {
                // The sender lives as long as this engine.
                let _ = rounds.wait_for(|desk| desk.round != round).await;
            };
            let tried = tokio::select! {
                biased;
                () = changed => None,
                tried = try_once(&*scanner) => Some(tried),
            };
            scanner.close().await;
            let Some(test) = tried else {
                continue;
            };
            let kept = desk.send_if_modified(|desk| {
                let holds = desk.round == round;
                // A trial without a result says nothing, and the one before no longer holds.
                if holds {
                    desk.trial = test.trial;
                }
                holds
            });
            if kept {
                return Ok(test);
            }
        }
    }
}

/// Asks about the pattern and about the text.
async fn try_once(scanner: &dyn Scanner) -> ScannerTest {
    let info = match scanner.info().await {
        Ok(info) => info,
        Err(reason) => {
            return ScannerTest {
                scanner: None,
                trial: None,
                reason: Some(reason),
            };
        }
    };
    let detects = match detects(scanner).await {
        Ok(detects) => detects,
        Err(reason) => {
            return ScannerTest {
                scanner: Some(info),
                trial: None,
                reason: Some(reason),
            };
        }
    };
    let at = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    ScannerTest {
        scanner: Some(info),
        trial: Some(ScannerTrial { at, detects }),
        reason: None,
    }
}

/// The names the two contents have in the scanner's history.
const PATTERN_NAME: &str = "rCommander-test-pattern.txt";
const TEXT_NAME: &str = "rCommander-harmless-text.txt";

/// Whether the scanner reports the pattern and not the text. An administrator's rule that blocks
/// the pattern is no detection.
async fn detects(scanner: &dyn Scanner) -> Result<bool, Reason> {
    let ask = |name: &str, unit, bytes| Sample {
        name: name.to_owned(),
        unit,
        bytes: Arc::new(bytes),
    };
    let pattern = match scanner.scan(ask(PATTERN_NAME, 0, test_pattern())).await {
        Scanned::Found { policy, .. } => !policy,
        Scanned::Clear => false,
        Scanned::Unchecked(reason) => return Err(reason),
    };
    let text = b"rCommander tries the virus scanner with this harmless text.\n".to_vec();
    match scanner.scan(ask(TEXT_NAME, 1, text)).await {
        Scanned::Found { .. } => Ok(false),
        Scanned::Clear => Ok(pattern),
        Scanned::Unchecked(reason) => Err(reason),
    }
}

#[cfg(test)]
#[path = "scans_tests.rs"]
mod tests;
