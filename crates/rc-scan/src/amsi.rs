//! Windows' virus protection through AMSI (RC-130-61), the interface by which a program hands a content
//! to whichever protection is registered. Only the bytes and the file's name go there; the name may
//! stay in the protection's history.
//!
//! The call blocks and cannot be stopped, so it runs on a thread of its own (`worker.rs`), which owns
//! the context, the session and the content. When a check is cancelled or takes too long, the answer
//! is given up at once and the thread ends when Windows is done; until then nothing new is asked.
//!
//! A content goes in one call, whole: a session lets a protection connect requests, but nobody
//! promises that it puts the parts of one file together. AMSI names no finding, and it does not say
//! when a protection skipped something ([`Info::silent_limits`]) or is switched off.
//!
//! The protection runs as a library in this process, that is how AMSI is made: if it crashes, the
//! program does. `windows.rs` has the calls and all the `unsafe`; the rest compiles everywhere.

use std::{sync::Arc, time::Duration};

use async_trait::async_trait;
use tokio::{
    sync::{Mutex, Semaphore},
    time::timeout,
};

use crate::{Info, Reason, Sample, Scanned, Scanner};

#[cfg(windows)]
mod windows;
mod worker;

use worker::Worker;

/// Results from here on are a finding (`AmsiResultIsMalware`, a macro in Windows' header).
const DETECTED: i32 = 32_768;
/// Results from here to [`BLOCKED_END`] are an administrator's rule.
const BLOCKED_START: i32 = 16_384;
const BLOCKED_END: i32 = 20_479;

/// What AMSI's number means here. Even `AMSI_RESULT_CLEAN` is only "nothing reported"; a negative
/// number is none of AMSI's.
fn verdict(result: i32) -> Scanned {
    let found = |policy| Scanned::Found { name: None, policy };
    if result >= DETECTED {
        found(false)
    } else if (BLOCKED_START..=BLOCKED_END).contains(&result) {
        found(true)
    } else if result >= 0 {
        Scanned::Clear
    } else {
        Scanned::Unchecked(Reason::ScannerAnswer)
    }
}

/// `amsi.dll` as the worker uses it; the tests have their own.
trait Library: Send + Sync {
    /// Whether any virus protection is registered. Says nothing about whether it checks.
    fn has_provider(&self) -> Result<bool, Failure>;
    /// Loads the library when it is not yet and opens a context for the program `app`.
    fn open(&self, app: &str) -> Result<Box<dyn Context>, Failure>;
}

/// An open context; dropping it closes it. It stays on the thread that opened it.
trait Context {
    fn open_session(&mut self) -> Result<(), Failure>;
    fn close_session(&mut self);
    /// AMSI's number for the content.
    fn scan(&mut self, name: &str, bytes: &[u8]) -> Result<i32, Failure>;
}

/// Why there is no number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Failure {
    /// No virus protection is registered.
    NoProvider,
    /// `amsi.dll` or one of its functions is missing.
    NoLibrary,
    /// The registered protections could not be read, with Windows' error.
    Registry(i32),
    /// A function failed, with its `HRESULT`.
    Call { call: &'static str, code: i32 },
    /// More bytes than one call takes.
    TooLarge,
    /// The thread ended without an answer.
    Ended,
}

impl Failure {
    fn reason(self) -> Reason {
        match self {
            Self::NoProvider | Self::NoLibrary => Reason::NoScanner,
            Self::TooLarge => Reason::TooLarge,
            Self::Registry(_) | Self::Call { .. } | Self::Ended => Reason::ScannerAnswer,
        }
    }

    fn log(self) {
        match self {
            // The state of the computer, not a fault.
            Self::NoProvider => tracing::debug!("no virus protection is registered with AMSI"),
            Self::NoLibrary => tracing::warn!("amsi.dll could not be loaded"),
            Self::Registry(error) => {
                tracing::warn!(error, "the registered virus protections could not be read");
            }
            Self::Call { call, code } => tracing::warn!("{call} failed with {code:#010x}"),
            Self::TooLarge => tracing::debug!("a content is too large for one call of AMSI"),
            Self::Ended => tracing::warn!("the thread that asks AMSI ended without an answer"),
        }
    }
}

/// How long to wait.
#[derive(Clone, Copy)]
struct Times {
    /// For an answer.
    answer: Duration,
    /// For a thread whose answer was given up.
    free: Duration,
}

impl Default for Times {
    fn default() -> Self {
        Self {
            answer: Duration::from_secs(150),
            free: Duration::from_secs(30),
        }
    }
}

/// What the one who asks right now knows of those before.
#[derive(Default)]
struct Turn {
    /// The last wait for the thread was in vain: not once more for every file.
    given_up: bool,
    /// The failure last logged, so that a thousand files do not log it a thousand times.
    logged: Option<Failure>,
}

/// The thread between two questions.
#[derive(Default)]
struct Idle {
    worker: Option<Worker>,
    /// How often the scanner was closed: a thread that was asked before does not come back here.
    closes: u64,
}

/// The virus protection registered with Windows.
pub struct Amsi {
    app: Arc<str>,
    max_bytes: u64,
    library: Arc<dyn Library>,
    times: Times,
    /// One question at a time.
    turn: Mutex<Turn>,
    idle: Mutex<Idle>,
    /// The one permit is a thread's for as long as it lives.
    free: Arc<Semaphore>,
}

impl Amsi {
    /// A scanner for contents up to `max_bytes`. `app` is the asking program with its version, as
    /// the protection sees it. Nothing is loaded or read yet.
    #[cfg(windows)]
    #[must_use]
    pub fn new(app: &str, max_bytes: u64) -> Self {
        Self::with_library(app, max_bytes, Arc::new(windows::Dll), Times::default())
    }

    fn with_library(app: &str, max_bytes: u64, library: Arc<dyn Library>, times: Times) -> Self {
        Self {
            app: app.into(),
            max_bytes,
            library,
            times,
            turn: Mutex::default(),
            idle: Mutex::default(),
            free: Arc::new(Semaphore::new(1)),
        }
    }

    /// One call takes a length of 32 bits.
    fn limit(&self) -> u64 {
        self.max_bytes.min(u64::from(u32::MAX))
    }

    /// AMSI's number for `sample`; without one only a context is opened, and there is no number.
    async fn ask(&self, sample: Option<Sample>) -> Result<Option<i32>, Reason> {
        let mut turn = self.turn.lock().await;
        if sample.is_none() {
            *turn = Turn::default();
        }
        let (worker, closes) = {
            let mut idle = self.idle.lock().await;
            (idle.worker.take(), idle.closes)
        };
        // Held here while it works: when this future is dropped or the time is up, the thread loses
        // the one who asks and ends after the call.
        let worker = match worker {
            Some(worker) => worker,
            None => self.start(&mut turn).await?,
        };
        match timeout(self.times.answer, worker.ask(sample)).await {
            Err(_) => {
                tracing::warn!("the virus protection did not answer in time");
                Err(Reason::ScannerTimeout)
            }
            Ok(Err(failure)) => {
                if turn.logged.replace(failure) != Some(failure) {
                    failure.log();
                }
                Err(failure.reason())
            }
            Ok(Ok(result)) => {
                turn.logged = None;
                let mut idle = self.idle.lock().await;
                if idle.closes == closes {
                    idle.worker = Some(worker);
                }
                Ok(result)
            }
        }
    }

    /// A new thread, once the one before is done with Windows.
    async fn start(&self, turn: &mut Turn) -> Result<Worker, Reason> {
        let free = self.free.clone();
        let permit = if turn.given_up {
            free.try_acquire_owned().ok()
        } else {
            timeout(self.times.free, free.acquire_owned())
                .await
                .ok()
                .and_then(Result::ok)
        };
        let Some(permit) = permit else {
            if !turn.given_up {
                tracing::warn!("the virus protection is still busy with an earlier file");
            }
            turn.given_up = true;
            return Err(Reason::ScannerTimeout);
        };
        turn.given_up = false;
        Worker::start(self.library.clone(), self.app.clone(), permit).map_err(|error| {
            tracing::warn!(%error, "no thread to ask AMSI on");
            Reason::ScannerAnswer
        })
    }
}

#[async_trait]
impl Scanner for Amsi {
    async fn info(&self) -> Result<Info, Reason> {
        self.close().await;
        self.ask(None).await?;
        Ok(Info {
            name: "Windows (AMSI)".to_owned(),
            version: None,
            signatures: None,
            limit: self.limit(),
            silent_limits: true,
        })
    }

    async fn scan(&self, sample: Sample) -> Scanned {
        if sample.bytes.is_empty() {
            return Scanned::Unchecked(Reason::TooSmall);
        }
        if sample.bytes.len() as u64 > self.limit() {
            return Scanned::Unchecked(Reason::TooLarge);
        }
        match self.ask(Some(sample)).await {
            Ok(Some(result)) => verdict(result),
            Ok(None) => Scanned::Unchecked(Reason::ScannerAnswer),
            Err(reason) => Scanned::Unchecked(reason),
        }
    }

    /// Does not wait: a thread still in a call closes session and context after it.
    async fn close(&self) {
        let mut idle = self.idle.lock().await;
        idle.closes += 1;
        idle.worker = None;
    }
}

#[cfg(test)]
#[path = "amsi/source_tests.rs"]
mod source;
#[cfg(test)]
#[path = "amsi_tests.rs"]
mod tests;
