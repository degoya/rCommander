//! What a job's runner is given: its backends, the queue's settings and hooks, and - for a job an
//! MCP call submitted - its read guard (`read_guard.rs`, RC-080-42).

use std::sync::{Arc, Weak};

use rc_vfs::{BackendId, Vfs};

use super::{Backend, Hooks, Inner, JobShared, Queue, lock, submit::Carried};
use crate::{
    JobId, JobSpec,
    read_guard::{JobGuard, marked},
    runner::{Resumption, Setup},
    servers::JobServers,
    speed::Way,
    update::place::ArchiveTurns,
};

/// The other jobs of the queue, for one of them: which are not over, and which archives they are at
/// work on. Held weakly, a running job keeps no queue alive.
pub(crate) struct LiveJobs(Weak<Inner>);

impl LiveJobs {
    /// Whether the job `id` is waiting or running. With the queue gone nobody can tell: yes.
    pub(crate) fn contains(&self, id: JobId) -> bool {
        let Some(inner) = self.0.upgrade() else {
            return true;
        };
        let job = lock(&inner.jobs).get(&id).cloned();
        job.is_some_and(|job| !job.is_finished())
    }

    /// The archives the queue's jobs are at work on.
    pub(crate) fn archive_turns(&self) -> ArchiveTurns {
        self.0
            .upgrade()
            .map(|inner| inner.turns.clone())
            .unwrap_or_default()
    }
}

impl Queue {
    /// Lets the jobs submitted or loaded from now on while `guards` apply (inside an MCP call)
    /// read only what they admit, also after a restart.
    pub fn set_read_guards(&self, guards: Arc<dyn crate::ReadGuards>) {
        lock(&self.inner.hooks).read_guards = Some(guards);
    }

    /// `spec` as a submitted job: marked `read_guarded` exactly when the read guards apply; a
    /// caller's own mark counts for nothing. A saved job keeps its mark ([`Queue::load`]).
    pub(super) fn marked(&self, spec: JobSpec) -> JobSpec {
        marked(spec, self.hooks().read_guards.as_ref())
    }

    /// What the job's runner is given: its backends, the settings, what it carries, how it resumes
    /// and, when it is guarded, the read guard of its source.
    pub(super) fn setup(
        &self,
        job: &Arc<JobShared>,
        spec: &JobSpec,
        (source, target): ((BackendId, Backend), Backend),
        carried: Carried,
        mut resume: Resumption,
    ) -> Setup {
        let options = spec.options;
        resume.servers = JobServers::of(&source.1, &target);
        let config = self.config();
        let hooks = self.hooks();
        resume.retry = config.retry;
        resume.reconnect = hooks.reconnect;
        // A plugin's tree puts its questions to the person at the window, never on a job an MCP
        // call submitted (RC-120-41): `read_guarded` marks every one of those.
        let seen = |vfs: Arc<dyn Vfs>| match vfs.attended() {
            Some(attended) if !options.read_guarded => attended,
            _ => vfs,
        };
        let read_guard = JobGuard::of(options.read_guarded, hooks.read_guards.as_ref());
        let way = Way::of(
            &spec.kind,
            &source.0,
            Arc::clone(&self.inner.speed),
            job.control.clone(),
        );
        Setup {
            job: Arc::clone(job),
            options,
            buffer_size: config.buffer_size,
            copy_on_server: config.copy_on_server,
            progress_interval: config.progress_interval,
            src_id: source.0,
            src: way.source(seen(source.1.vfs)),
            trash: source.1.trash,
            dst: way.target(seen(target.vfs)),
            journal: carried.journal,
            seen: carried.seen,
            archive: config.archive,
            resume,
            read_guard,
            archive_release: hooks.archive_release,
            ignore: hooks.ignore,
            scans: hooks.scans,
            new_files: hooks.new_files,
            live: LiveJobs(Arc::downgrade(&self.inner)),
            way,
        }
    }

    /// The server the backend registered for `id` reaches, as it was named.
    #[must_use]
    pub fn server_of(&self, id: &BackendId) -> Option<String> {
        lock(&self.inner.backends)
            .get(id)
            .and_then(|backend| backend.server.clone())
    }

    /// Lets an archive update ask `hook` to let go of its archive before replacing it
    /// (RC-110-05): the engine closes the archive's reading sessions.
    pub fn set_archive_release(&self, hook: Arc<dyn crate::ArchiveRelease>) {
        lock(&self.inner.hooks).archive_release = Some(hook);
    }

    /// The panels' ignore list for the copies and moves started from now on, `None` while it is
    /// off (RC-100-92): they leave out what it hides.
    pub fn set_ignore(&self, rule: Option<Arc<dyn crate::IgnoreRule>>) {
        lock(&self.inner.hooks).ignore = rule;
    }

    /// Limits what the jobs move to and from servers to `rate` bytes a second, all of them together;
    /// 0 is no limit. It holds at once, for the running jobs too. A limit below
    /// [`crate::MIN_SPEED_LIMIT`] is raised to it.
    pub fn set_speed_limit(&self, rate: u64) {
        self.inner.speed.set(rate);
    }

    /// The limit of [`Queue::set_speed_limit`] in bytes a second, 0 for none.
    #[must_use]
    pub fn speed_limit(&self) -> u64 {
        self.inner.speed.rate()
    }

    /// Whether the copies started from now on within one server are made by the server itself, where
    /// it can (`system_copy.rs`, RC-130-87).
    pub fn set_copy_on_server(&self, on: bool) {
        lock(&self.inner.config).copy_on_server = on;
    }

    /// What [`Queue::set_copy_on_server`] says.
    #[must_use]
    pub fn copies_on_server(&self) -> bool {
        self.config().copy_on_server
    }

    /// The store, the reconnect hook and the read guards as set now.
    pub(super) fn hooks(&self) -> Hooks {
        lock(&self.inner.hooks).clone()
    }
}
