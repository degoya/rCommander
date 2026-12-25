//! A job's way into the queue: its backends checked, its place in its list and its lane, and what
//! it carries beside its spec - a rename's journal, or the files a person saw before
//! (`seen.rs`, RC-130-26).

use std::sync::Arc;

use super::{
    Queue, QueueListId,
    task::{run, watched},
};
use crate::{JobSnapshot, JobSpec, OpsError, SeenFiles, journal::StepJournal, runner::Resumption};

/// What a job carries beside its spec; a restart does not keep it.
#[derive(Clone, Default)]
pub(super) struct Carried {
    pub(super) journal: Option<Arc<dyn StepJournal>>,
    pub(super) seen: Option<Arc<SeenFiles>>,
}

impl Queue {
    /// [`Queue::submit_into`] with all a job can carry.
    pub(super) fn submit_with(
        &self,
        spec: JobSpec,
        carried: Carried,
        list: QueueListId,
    ) -> Result<JobSnapshot, OpsError> {
        self.submit_marked(self.marked(spec), carried, list)
    }

    /// [`Queue::submit_with`] for a `spec` whose read guard is decided already.
    pub(super) fn submit_marked(
        &self,
        spec: JobSpec,
        carried: Carried,
        list: QueueListId,
    ) -> Result<JobSnapshot, OpsError> {
        let (setup_src, setup_dst) = self.check(&spec.kind)?;
        let job = self.accept(&spec, list, None)?;
        self.forget_finished();
        let snapshot = job.snapshot();
        let lane = self.enter_lane(&job, &spec.kind);
        let resume = Resumption {
            store: self.hooks().store,
            ..Resumption::default()
        };
        let backends = (setup_src, setup_dst);
        let setup = self.setup(&job, &spec, backends, carried, resume);
        let (watching, new_files) = (Arc::clone(&job), setup.new_files.clone());
        let work = run(job, spec.kind, lane, setup);
        tokio::spawn(watched(watching, new_files, work));
        Ok(snapshot)
    }

    /// Whether every job of `specs` can work, as submitting checks it; none is accepted. For
    /// jobs that go into the queue one by one and are to be all queued or none.
    ///
    /// # Errors
    ///
    /// As [`Queue::submit_into`], for the first job that cannot work.
    pub fn check_all(&self, specs: &[JobSpec]) -> Result<(), OpsError> {
        specs
            .iter()
            .try_for_each(|spec| self.check(&spec.kind).map(|_| ()))
    }

    /// [`Queue::submit_batch`] for the jobs of a comparison: those that go by what was seen
    /// ([`crate::JobOptions::as_seen`]) act on the files of `seen` alone.
    ///
    /// # Errors
    ///
    /// As [`Queue::submit_batch`].
    pub fn submit_seen(
        &self,
        specs: Vec<JobSpec>,
        seen: Arc<SeenFiles>,
        list: QueueListId,
    ) -> Result<Vec<JobSnapshot>, OpsError> {
        self.submit_all(specs, Some(seen), list)
    }
}
