//! The queue's virus checks (`scan.rs`, RC-130-62): the hook they work with, the check of
//! new files, and their common end.

use std::sync::Arc;

use super::{JobShared, Queue, QueueListId, lock, submit::Carried};
use crate::{
    Arrived, JobKind, JobOptions, JobSnapshot, JobSpec, NewFiles, OpsError,
    scan::{Scanning, Scans},
};

impl Queue {
    /// Lets the queue check files for viruses with the scanner of `scans`; without one it accepts no
    /// check (`scan_no_scanner`).
    pub fn set_scans(&self, scans: Arc<dyn Scans>) {
        lock(&self.inner.hooks).scans = Some(Scanning::new(scans));
    }

    /// Tells `hook` of the files that jobs submitted from now on unpack or get from a server
    /// (RC-130-66).
    pub fn set_new_files(&self, hook: Arc<dyn NewFiles>) {
        lock(&self.inner.hooks).new_files = Some(hook);
    }

    /// Checks the files of `arrived` for viruses in a job of its own in the list `list`. It is
    /// guarded when the operation that brought them was, although no MCP call is at work here.
    ///
    /// # Errors
    ///
    /// As [`Queue::submit_into`].
    pub fn check_arrived(
        &self,
        arrived: Arrived,
        list: QueueListId,
    ) -> Result<JobSnapshot, OpsError> {
        let guarded = arrived.guarded;
        let mut spec = self.marked(JobSpec {
            kind: arrived.into_check(),
            options: JobOptions::default(),
        });
        spec.options.read_guarded |= guarded;
        self.submit_marked(spec, Carried::default(), list)
    }

    /// Ends every virus check, running, waiting or paused, because the virus check was switched off:
    /// what is done stays in the reports, the rest counts as `switched_off`. Other jobs go on.
    pub fn stop_scans(&self) {
        let jobs: Vec<Arc<JobShared>> = lock(&self.inner.jobs).values().cloned().collect();
        for job in jobs {
            let checks = job.update(|snapshot| {
                matches!(snapshot.kind, JobKind::Scan { .. }) && !snapshot.state.is_finished()
            });
            if checks {
                job.switch_off();
                job.control.cancel();
            }
        }
    }
}
