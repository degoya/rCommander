//! A scripted [`Scanner`] for tests: no scanner of the computer is asked, and what it was given is
//! remembered. Without a script it reports the test pattern and nothing else.

use std::sync::{
    Mutex,
    atomic::{AtomicUsize, Ordering},
};

use async_trait::async_trait;

use crate::{Info, Reason, Sample, Scanned, Scanner, test_pattern};

/// The largest content the fake takes unless [`FakeScanner::limit`] says otherwise.
const LIMIT: u64 = 1024 * 1024;

/// What the fake was asked about, without the content.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asked {
    pub name: String,
    pub unit: u64,
    pub len: usize,
}

/// The scripted scanner.
pub struct FakeScanner {
    info: Result<Info, Reason>,
    answers: Vec<(String, Scanned)>,
    silent: Vec<String>,
    asked: Mutex<Vec<Asked>>,
    infos: AtomicUsize,
    closes: AtomicUsize,
}

impl Default for FakeScanner {
    fn default() -> Self {
        Self {
            info: Ok(Info {
                name: "Fake".to_owned(),
                version: Some("1.0".to_owned()),
                signatures: None,
                limit: LIMIT,
                silent_limits: false,
            }),
            answers: Vec::new(),
            silent: Vec::new(),
            asked: Mutex::default(),
            infos: AtomicUsize::new(0),
            closes: AtomicUsize::new(0),
        }
    }
}

impl FakeScanner {
    /// A computer without a usable scanner: `info` and every `scan` answer with `reason`.
    #[must_use]
    pub fn missing(reason: Reason) -> Self {
        Self {
            info: Err(reason),
            ..Self::default()
        }
    }

    /// Takes contents up to `limit` bytes.
    #[must_use]
    pub fn limit(mut self, limit: u64) -> Self {
        if let Ok(info) = &mut self.info {
            info.limit = limit;
        }
        self
    }

    /// Answers `scanned` for the content named `name`.
    #[must_use]
    pub fn answer(mut self, name: &str, scanned: Scanned) -> Self {
        self.answers.push((name.to_owned(), scanned));
        self
    }

    /// Never answers for the content named `name`: a scanner still at work when a check is
    /// cancelled. [`FakeScanner::asked`] lists it as soon as the scanner has it.
    #[must_use]
    pub fn silent(mut self, name: &str) -> Self {
        self.silent.push(name.to_owned());
        self
    }

    /// The contents it was asked about, in order.
    #[must_use]
    pub fn asked(&self) -> Vec<Asked> {
        self.asked.lock().expect("no test panicked").clone()
    }

    /// Whether anybody turned to it at all, `info` included.
    #[must_use]
    pub fn touched(&self) -> bool {
        self.infos.load(Ordering::SeqCst) > 0 || !self.asked().is_empty()
    }

    /// How often it was closed.
    #[must_use]
    pub fn closes(&self) -> usize {
        self.closes.load(Ordering::SeqCst)
    }
}

#[async_trait]
impl Scanner for FakeScanner {
    async fn info(&self) -> Result<Info, Reason> {
        self.infos.fetch_add(1, Ordering::SeqCst);
        self.info.clone()
    }

    async fn scan(&self, sample: Sample) -> Scanned {
        self.asked.lock().expect("no test panicked").push(Asked {
            name: sample.name.clone(),
            unit: sample.unit,
            len: sample.bytes.len(),
        });
        let limit = match &self.info {
            Ok(info) => info.limit,
            Err(reason) => return Scanned::Unchecked(*reason),
        };
        if sample.bytes.len() as u64 > limit {
            return Scanned::Unchecked(Reason::TooLarge);
        }
        if self.silent.contains(&sample.name) {
            std::future::pending::<()>().await;
        }
        if let Some((_, scanned)) = self.answers.iter().find(|(name, _)| *name == sample.name) {
            return scanned.clone();
        }
        let pattern = test_pattern();
        if sample
            .bytes
            .windows(pattern.len())
            .any(|window| window == pattern)
        {
            Scanned::found("Test-Pattern")
        } else {
            Scanned::Clear
        }
    }

    async fn close(&self) {
        self.closes.fetch_add(1, Ordering::SeqCst);
    }
}

#[cfg(test)]
#[path = "testing_tests.rs"]
mod tests;
