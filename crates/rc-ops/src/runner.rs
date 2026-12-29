//! One running job: its backends, its progress, and how it asks its caller.
//!
//! The work itself is in `walk.rs` (counting), `copy.rs` (copy and move) with `stream_pair.rs`
//! (a file's two streams at once), `delete.rs` (delete and mkdir), `rename.rs` (the steps of a
//! multi-rename), `archive_test.rs` (the test of an archive), `scan.rs` (the virus check) and `checksum.rs` (checksum files,
//! split, combine), each an `impl Runner` block. Every step that can fail goes through
//! [`attempt!`]: on failure the job asks (or follows `on_error`) and retries, skips or stops.

use std::{path::Path, sync::Arc, time::Instant};

use rc_vfs::{ArchivePassword, ArchiveSettings, BackendId, Vfs, VfsError, VfsPath};

use crate::{
    Answer, ConflictChoice, ErrorChoice, ErrorPolicy, Failure, JobChange, JobKind, JobOptions,
    OpsError, Progress, Question,
    control::Cancelled,
    journal::StepJournal,
    persist::{FileMark, TransferStore},
    progress::{Meter, Throttle},
    queue::{JobShared, LiveJobs},
    resume::{Reconnect, RetryPolicy},
    servers::JobServers,
    speed::Way,
    stream_pair::Buffers,
    trash::Trash,
};

/// Why a job stops before its end.
#[derive(Debug)]
pub(crate) enum Stop {
    /// The caller cancelled, or answered a conflict with `Cancel`.
    Cancelled,
    /// A file failed and the answer (or `on_error`) was to stop.
    /// Boxed so the `Err` side of every step stays small.
    Failed(Box<Failure>),
}

impl From<Cancelled> for Stop {
    fn from(_: Cancelled) -> Self {
        Self::Cancelled
    }
}

/// How one step ends when it does not succeed: the job stops, or this one file failed.
#[derive(Debug)]
pub(crate) enum Step {
    Stop(Stop),
    Fail(OpsError),
}

impl From<Stop> for Step {
    fn from(stop: Stop) -> Self {
        Self::Stop(stop)
    }
}

impl From<Cancelled> for Step {
    fn from(_: Cancelled) -> Self {
        Self::Stop(Stop::Cancelled)
    }
}

impl From<OpsError> for Step {
    fn from(error: OpsError) -> Self {
        Self::Fail(error)
    }
}

impl From<VfsError> for Step {
    fn from(error: VfsError) -> Self {
        Self::Fail(error.into())
    }
}

/// Runs `$op` (a `Result<T, Step>` expression, evaluated again on each retry) until it
/// succeeds - `Some(value)` - or the failure is skipped - `None`; a stop returns from the
/// enclosing function, which returns `Result<_, Stop>`.
macro_rules! attempt {
    ($runner:expr, $path:expr, $op:expr) => {
        loop {
            match $op {
                Ok(value) => break Some(value),
                Err($crate::runner::Step::Stop(stop)) => return Err(stop),
                Err($crate::runner::Step::Fail(error)) => {
                    match $runner.failed($path, error).await? {
                        $crate::ErrorChoice::Skip => break None,
                        _ => continue,
                    }
                }
            }
        }
    };
}
pub(crate) use attempt;

/// Fixed for the life of the job.
pub(crate) struct Setup {
    pub(crate) job: Arc<JobShared>,
    pub(crate) options: JobOptions,
    pub(crate) buffer_size: usize,
    /// A server copies its own files (`system_copy.rs`, RC-130-87).
    pub(crate) copy_on_server: bool,
    pub(crate) progress_interval: std::time::Duration,
    pub(crate) src_id: BackendId,
    pub(crate) src: Arc<dyn Vfs>,
    pub(crate) trash: Option<Arc<dyn Trash>>,
    pub(crate) dst: Arc<dyn Vfs>,
    pub(crate) journal: Option<Arc<dyn StepJournal>>,
    pub(crate) seen: Option<Arc<crate::SeenFiles>>,
    pub(crate) archive: ArchiveSettings,
    pub(crate) resume: Resumption,
    /// The read guard of a job an MCP call submitted (`read_guard.rs`); `None` otherwise.
    pub(crate) read_guard: Option<crate::read_guard::JobGuard>,
    /// What lets go of an archive before an update replaces it (RC-110-05).
    pub(crate) archive_release: Option<Arc<dyn crate::ArchiveRelease>>,
    /// The panels' ignore list, while it is on (RC-100-92).
    pub(crate) ignore: Option<Arc<dyn crate::IgnoreRule>>,
    /// What a virus check works with (RC-130-62).
    pub(crate) scans: Option<crate::scan::Scanning>,
    /// Who wants to know of the files new on this computer (RC-130-66).
    pub(crate) new_files: Option<Arc<dyn crate::NewFiles>>,
    pub(crate) live: LiveJobs,
    /// Which of the job's bytes the speed limit counts; `src` and `dst` are under it already.
    pub(crate) way: Way,
}

/// What a transfer needs to survive a lost connection and a restart (RC-060-07).
#[derive(Clone, Default)]
pub(crate) struct Resumption {
    pub(crate) retry: RetryPolicy,
    pub(crate) reconnect: Option<Arc<dyn Reconnect>>,
    pub(crate) store: Option<Arc<dyn TransferStore>>,
    /// The job's record in the store, once kept.
    pub(crate) record: Option<i64>,
    /// The file a restored job was writing when it stopped.
    pub(crate) mark: Option<FileMark>,
    /// Put back into the queue after a restart: files already complete at the target count as
    /// done.
    pub(crate) restored: bool,
    /// The servers it began on; those of the record until a restored job is set up.
    pub(crate) servers: JobServers,
}

pub(crate) struct Runner {
    pub(crate) job: Arc<JobShared>,
    pub(crate) options: JobOptions,
    pub(crate) buffer_size: usize,
    /// A server copies its own files, until one says that it does not (RC-130-87).
    pub(crate) copy_on_server: bool,
    /// The stream pair's buffers, made once for all the job's files (RC-080-45).
    pub(crate) buffers: Buffers,
    pub(crate) src_id: BackendId,
    pub(crate) src: Arc<dyn Vfs>,
    pub(crate) trash: Option<Arc<dyn Trash>>,
    pub(crate) dst: Arc<dyn Vfs>,
    /// Where a rename job records its steps.
    pub(crate) journal: Option<Arc<dyn StepJournal>>,
    /// The files a person saw before the job, and the folders last listed again (`seen.rs`).
    pub(crate) seen: Option<Arc<crate::SeenFiles>>,
    pub(crate) relisted: Vec<crate::seen::Relisted>,
    /// What the job may not read (`read_guard.rs`).
    pub(crate) read_guard: Option<crate::read_guard::JobGuard>,
    pub(crate) progress: Progress,
    /// Moving may still rename within one backend (until a rename crosses devices).
    pub(crate) rename_ok: bool,
    /// A move: each copied file's size is checked before its source goes.
    pub(crate) moving: bool,
    /// The target is a disk or a server: files are written under a part name (`staging.rs`).
    pub(crate) staged: bool,
    /// A copy or move to or from a server, or from disk to disk: its part files are kept and
    /// continued (`resume.rs`). Out of an archive a file is staged but starts over.
    pub(crate) resumable: bool,
    /// The target's backend, once a transfer knows it: the one a lost connection reopens.
    pub(crate) dst_id: Option<BackendId>,
    /// The target, when the write side of a file's stream failed: the failure names the side
    /// that failed (`stream_pair.rs`, RC-060-06). Cleared when a file's attempt starts, taken by
    /// [`Runner::failed`].
    pub(crate) failed_on: Option<VfsPath>,
    /// Whether the last failure was the target's own answer: `failed_on` without its name, which an
    /// unpacking does not know (RC-130-13).
    pub(crate) target_answered: bool,
    pub(crate) retry: RetryPolicy,
    pub(crate) reconnect: Option<Arc<dyn Reconnect>>,
    pub(crate) store: Option<Arc<dyn TransferStore>>,
    pub(crate) record: Option<i64>,
    pub(crate) mark: Option<FileMark>,
    pub(crate) restored: bool,
    /// The servers the job began on: a backend opened again reaches the same ones.
    pub(crate) servers: JobServers,
    /// How archives are read when unpacking.
    pub(crate) archive: ArchiveSettings,
    /// What lets go of an archive before an update replaces it (RC-110-05).
    pub(crate) archive_release: Option<Arc<dyn crate::ArchiveRelease>>,
    /// Which jobs are not over: their temporary archives are not leftovers (RC-130-19).
    pub(crate) live: LiveJobs,
    /// The speed limit over `src` and `dst`, for one opened again (`speed.rs`, RC-130-83).
    pub(crate) way: Way,
    /// What a copy's or a move's walk leaves out (`ignore.rs`); `None` for every other job.
    pub(crate) ignore: Option<Arc<dyn crate::IgnoreRule>>,
    /// What a virus check works with (`scan.rs`).
    pub(crate) scans: Option<crate::scan::Scanning>,
    /// Who wants to know of new files, and those of this job (`arrivals.rs`); `None` while nobody
    /// does.
    pub(crate) new_files: Option<Arc<dyn crate::NewFiles>>,
    pub(crate) arrived: Option<crate::Arrived>,
    /// The walk lists the names a folder's listing left out (`walk.rs`, RC-130-26).
    pub(crate) tells_left_out: bool,
    /// The Mark-of-the-Web the files written carry on (`zone_keep.rs`, RC-110-56).
    pub(crate) zone: crate::zone_keep::ZoneState,
    /// A time or rights the target did not take was listed (`staging.rs`, RC-120-26).
    pub(crate) attributes_listed: bool,
    /// The versions of the sources read, and of the target to be replaced (`versions.rs`,
    /// RC-130-13).
    pub(crate) sources: crate::versions::SourceVersions,
    pub(crate) replaces: Option<crate::versions::Replaces>,
    /// What became of the file a failed copy was writing.
    pub(crate) ending: crate::versions::Ending,
    /// Whether the folders a move last looked at are one (`same_place.rs`, RC-120-87).
    pub(crate) folders: Option<crate::same_place::SeenFolders>,
    meter: Meter,
    throttle: Throttle,
    /// The progress moved since the snapshot last took it (RC-080-45).
    unpublished: bool,
    /// A conflict answer given "for all".
    pub(crate) remembered: Option<ConflictChoice>,
}

impl Runner {
    pub(crate) fn new(setup: Setup) -> Self {
        Self {
            job: setup.job,
            options: setup.options,
            buffer_size: setup.buffer_size.max(1),
            copy_on_server: setup.copy_on_server,
            buffers: Buffers::default(),
            src_id: setup.src_id,
            src: setup.src,
            trash: setup.trash,
            dst: setup.dst,
            journal: setup.journal,
            seen: setup.seen,
            relisted: Vec::new(),
            read_guard: setup.read_guard,
            progress: Progress::default(),
            rename_ok: true,
            moving: false,
            staged: false,
            resumable: false,
            dst_id: None,
            failed_on: None,
            target_answered: false,
            retry: setup.resume.retry,
            reconnect: setup.resume.reconnect,
            store: setup.resume.store,
            record: setup.resume.record,
            mark: setup.resume.mark,
            restored: setup.resume.restored,
            servers: setup.resume.servers,
            archive: setup.archive,
            archive_release: setup.archive_release,
            live: setup.live,
            way: setup.way,
            ignore: setup.ignore,
            scans: setup.scans,
            new_files: setup.new_files,
            arrived: None,
            tells_left_out: true,
            zone: crate::zone_keep::ZoneState::default(),
            attributes_listed: false,
            sources: crate::versions::SourceVersions::default(),
            replaces: None,
            ending: crate::versions::Ending::default(),
            folders: None,
            meter: Meter::default(),
            throttle: Throttle::new(setup.progress_interval),
            unpublished: false,
            remembered: None,
        }
    }

    /// Does the job; the progress at its end comes with the outcome.
    pub(crate) async fn run(&mut self, kind: &JobKind) -> Result<(), Stop> {
        // Only a copy's or a move's walk leaves out what the ignore list hides (`ignore.rs`).
        let transfer = matches!(
            kind,
            JobKind::Copy { .. }
                | JobKind::Move { .. }
                | JobKind::CopyAs { .. }
                | JobKind::MoveAs { .. }
        );
        if !transfer {
            self.ignore = None;
        }
        self.tells_left_out = !matches!(kind, JobKind::Delete { .. });
        self.note_arrivals(kind).await;
        match kind {
            JobKind::Copy { sources, target } => self.transfer(sources, target, false).await,
            JobKind::Move { sources, target } => self.transfer(sources, target, true).await,
            JobKind::Delete { sources, mode } => self.delete(sources, *mode).await,
            JobKind::Mkdir { path } => self.mkdir(path).await,
            JobKind::Rename {
                dir,
                steps,
                rollback,
                ..
            } => self.rename(dir, steps, *rollback).await,
            JobKind::CopyAs { source, target } => self.transfer_as(source, target, false).await,
            JobKind::MoveAs { source, target } if self.changes_case_only(source, target) => {
                self.rename_case(source, target).await
            }
            JobKind::MoveAs { source, target } => self.transfer_as(source, target, true).await,
            JobKind::TestArchive { archive } => self.test_archive(archive).await,
            JobKind::Scan {
                sources,
                archives,
                written,
            } => match written {
                // The new files alone, not the folder they lie in (RC-130-66).
                Some(written) => self.scan(&written.sources(), *archives).await,
                None => self.scan(sources, *archives).await,
            },
            JobKind::Extract {
                archives,
                target,
                settings,
            } => self.extract(archives, target, settings).await,
            JobKind::Pack {
                sources,
                target,
                settings,
                there,
            } => self.pack(sources, target, settings, there).await,
            JobKind::ArchiveUpdate {
                archive,
                add,
                under,
                remove,
                stamp,
                settings,
            } => {
                let change = crate::update::Change {
                    archive,
                    add,
                    under,
                    remove,
                    stamp: *stamp,
                    settings,
                };
                self.archive_update(&change).await
            }
            JobKind::ChecksumCreate { .. }
            | JobKind::ChecksumVerify { .. }
            | JobKind::Split { .. }
            | JobKind::Combine { .. } => self.checksum(kind).await,
        }
    }

    /// `path` on the source backend.
    pub(crate) fn src_path(&self, path: &Path) -> VfsPath {
        VfsPath {
            backend: self.src_id.clone(),
            path: path.to_path_buf(),
        }
    }

    /// Waits while paused; stops when cancelled.
    pub(crate) async fn checkpoint(&mut self) -> Result<(), Stop> {
        let paused = self.job.control.is_paused();
        if paused {
            // A paused job's snapshot shows how far it got.
            self.publish();
        }
        self.job.control.checkpoint().await?;
        if paused {
            self.meter.reset();
        }
        Ok(())
    }

    /// Publishes the progress when the throttle (or `force`) lets it: into the snapshot and as
    /// an event. Between two, the snapshot keeps the last one - no lock and no copy per buffer
    /// (RC-080-45); a pause or a question publishes what is left ([`Runner::publish`]).
    pub(crate) fn tick(&mut self, force: bool) {
        let now = Instant::now();
        if !(self.throttle.ready(now) || force) {
            self.unpublished = true;
            return;
        }
        self.progress.measure(&mut self.meter, now);
        self.unpublished = false;
        let progress = self.progress.clone();
        self.job
            .update(|snapshot| snapshot.progress = progress.clone());
        self.job.emit(JobChange::Progress { progress });
    }

    /// The progress not yet published into the snapshot, before the job waits: on a pause or a
    /// question the snapshot shows where it stands. No event: the pause or the question is one.
    pub(crate) fn publish(&mut self) {
        if std::mem::take(&mut self.unpublished) {
            let progress = self.progress.clone();
            self.job.update(|snapshot| snapshot.progress = progress);
        }
    }

    /// Counts `files` files of `bytes` bytes as done (copied, skipped or failed).
    pub(crate) fn count_done(&mut self, files: u64, bytes: u64) {
        self.progress.files_done += files;
        self.progress.bytes_done = self.progress.bytes_done.saturating_add(bytes);
        self.tick(false);
    }

    /// Counts a file a conflict answer skipped.
    pub(crate) fn count_skipped(&mut self, bytes: u64) {
        self.job.update(|snapshot| snapshot.skipped += 1);
        self.count_done(1, bytes);
    }

    /// A failing step on `path`: retry or skip (recorded as a failure), or stop.
    pub(crate) async fn failed(
        &mut self,
        path: &VfsPath,
        error: OpsError,
    ) -> Result<ErrorChoice, Stop> {
        let mut failure = Failure::new(path, &error);
        failure.target = self.failed_on.take().map(Box::new);
        let choice = match self.options.on_error {
            ErrorPolicy::Skip => ErrorChoice::Skip,
            ErrorPolicy::Cancel => ErrorChoice::Cancel,
            ErrorPolicy::Ask => match self.ask(Question::Error(failure.clone())).await? {
                Answer::Error { choice } => choice,
                // `Queue::answer` lets only fitting answers through.
                _ => ErrorChoice::Cancel,
            },
        };
        match choice {
            ErrorChoice::Retry => Ok(ErrorChoice::Retry),
            ErrorChoice::Skip => {
                self.job.update(|snapshot| snapshot.failures.push(failure));
                Ok(ErrorChoice::Skip)
            }
            ErrorChoice::Cancel => {
                // The operation stops: the other jobs of its batch too (RC-010-14).
                self.job.cancel_siblings();
                Err(Stop::Failed(Box::new(failure)))
            }
        }
    }

    /// Asks the caller and waits; a cancel while waiting stops the job.
    pub(crate) async fn ask(&mut self, question: Question) -> Result<Answer, Stop> {
        self.publish();
        let (number, answer) = self.job.ask(question.clone());
        self.job.emit(JobChange::Question { number, question });
        let answer = tokio::select! {
            answer = answer => answer.ok(),
            () = self.job.control.cancelled() => None,
        };
        self.job.settle();
        self.job.emit(JobChange::Answered);
        self.meter.reset();
        answer.ok_or(Stop::Cancelled)
    }

    /// The password of the encrypted `archive`, asked of the caller (`wrong`: the last one did
    /// not fit); `None` when the person skips it, or at once when the job may not ask (an
    /// `on_error` preset, as every MCP job has). A cancel while waiting stops the job.
    pub(crate) async fn ask_password(
        &mut self,
        archive: &VfsPath,
        wrong: bool,
    ) -> Result<Option<ArchivePassword>, Stop> {
        if self.options.on_error != ErrorPolicy::Ask {
            return Ok(None);
        }
        let question = Question::Password {
            archive: archive.clone(),
            wrong,
        };
        self.publish();
        let (number, answer) = self.job.ask_password(question.clone());
        self.job.emit(JobChange::Question { number, question });
        let answer = tokio::select! {
            answer = answer => answer.ok(),
            () = self.job.control.cancelled() => None,
        };
        self.job.settle();
        self.job.emit(JobChange::Answered);
        self.meter.reset();
        answer.ok_or(Stop::Cancelled)
    }
}
