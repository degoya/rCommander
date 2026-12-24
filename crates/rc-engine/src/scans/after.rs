//! The check after unpacking and after a copy from a server (RC-130-66), and what an agent sees of
//! a person's checks.
//!
//! The switches are asked twice: as the job begins, else the queue keeps no list of its files, and
//! again before the check is submitted. `scan.enabled` goes first both times. The check is a job of
//! its own; whatever becomes of it, the job that brought the files has ended before.

use async_trait::async_trait;
use rc_ops::{Arrival, Arrived, Failure, JobKind, JobReport, JobSnapshot, NewFiles, Question};
use rc_vfs::VfsPath;

use super::ScanHooks;
use crate::{
    Engine, Outcome,
    settings::{SCAN_AFTER_DOWNLOAD_KEY, SCAN_AFTER_EXTRACT_KEY},
};

#[async_trait]
impl NewFiles for ScanHooks {
    async fn wanted(&self, how: Arrival) -> bool {
        match self.engine() {
            Some(engine) => engine.checks_arrival(how).await,
            None => false,
        }
    }

    async fn arrived(&self, arrived: Arrived) {
        let Some(engine) = self.engine() else {
            return;
        };
        if !engine.checks_arrival(arrived.how).await {
            return;
        }
        if let Err(error) = engine.check_arrived(arrived).await {
            tracing::warn!(code = error.code(), "new files are not checked for viruses");
        }
    }
}

impl Engine {
    /// Whether files that come `how` are checked: the virus check is on, and so is the switch for
    /// one of the ways.
    async fn checks_arrival(&self, how: Arrival) -> bool {
        self.scan_enabled().await
            && ((how.unpacked && self.setting_on(SCAN_AFTER_EXTRACT_KEY).await)
                || (how.downloaded && self.setting_on(SCAN_AFTER_DOWNLOAD_KEY).await))
    }
}

/// Takes every name out of the checks a person's action began, running or over, for the answer to an
/// MCP call: they may name what is kept from agents. The state and the counts stay, and so does an
/// agent's own check, whose job read nothing that is kept.
pub(crate) fn without_persons_files(outcome: &mut Outcome) {
    match outcome {
        Outcome::Job(job) => without_files(job),
        Outcome::Jobs { jobs } => jobs.iter_mut().for_each(without_files),
        Outcome::Queue { entries } => entries
            .iter_mut()
            .for_each(|entry| without_files(&mut entry.job)),
        _ => {}
    }
}

fn without_files(job: &mut JobSnapshot) {
    if job.options.read_guarded || !matches!(job.kind, JobKind::Scan { .. }) {
        return;
    }
    if let JobKind::Scan { sources, .. } = &mut job.kind {
        sources.clear();
    }
    job.progress.current = None;
    job.failures.iter_mut().for_each(without_place);
    match &mut job.question {
        Some(Question::ScanVolume(volume)) => volume.place = VfsPath::local(""),
        Some(Question::Error(failure)) => without_place(failure),
        // A check asks nothing else.
        question => *question = None,
    }
    if let Some(JobReport::Scanned { report }) = &mut job.report {
        report.omitted += report.lines.len() as u64;
        report.lines.clear();
    }
}

/// Leaves of `failure` what went wrong; its message and a plugin's words may name the file too.
fn without_place(failure: &mut Failure) {
    failure.path = VfsPath::local("");
    failure.target = None;
    failure.message.clone_from(&failure.code);
    failure.said = None;
}

#[cfg(test)]
#[path = "after_tests.rs"]
mod tests;
