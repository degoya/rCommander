//! A job as both sides hold it: the snapshot, the flags, the open question, its list.

use std::sync::{
    Arc, Mutex, MutexGuard,
    atomic::{AtomicBool, AtomicU64, Ordering},
};

use rc_vfs::{ArchivePassword, VfsPath};
use tokio::sync::{oneshot, watch};

use super::batch::Batch;
use crate::recover::LockOrRecover as _;
use crate::{
    Answer, ErrorPolicy, EventSink, Failure, JobChange, JobEvent, JobId, JobSnapshot, JobSpec,
    JobState, OpsError, Progress, Question, check_name, control::Control, runner::Stop,
};

pub(crate) struct JobShared {
    pub(crate) id: JobId,
    pub(crate) control: Control,
    /// The list it belongs to ([`crate::QueueListId`], RC-010-15).
    list: AtomicU64,
    /// The other jobs of its operation, when it is one of several (`batch.rs`, RC-010-14).
    pub(crate) batch: Option<Arc<Batch>>,
    /// The virus check was switched off while the job, one of its checks, was not over.
    switched_off: AtomicBool,
    state: Mutex<Held>,
    done: watch::Sender<bool>,
    sink: EventSink,
}

/// Snapshot and question under one lock, so an answer never finds one without the other.
struct Held {
    snapshot: JobSnapshot,
    pending: Option<oneshot::Sender<Answer>>,
    /// The open password question of an extraction; `None` answers "skip this archive".
    password: Option<oneshot::Sender<Option<ArchivePassword>>>,
}

impl Held {
    /// The job waits on `question` from now on; the question's number.
    fn put_up(&mut self, question: Question) -> u64 {
        self.snapshot.question = Some(question);
        self.snapshot.asked += 1;
        self.snapshot.state = JobState::Waiting;
        self.snapshot.asked
    }
}

impl JobShared {
    pub(crate) fn new(
        id: JobId,
        spec: &JobSpec,
        sink: EventSink,
        batch: Option<&Arc<Batch>>,
    ) -> Self {
        Self {
            id,
            control: Control::default(),
            list: AtomicU64::new(crate::DEFAULT_LIST),
            batch: batch.cloned(),
            switched_off: AtomicBool::new(false),
            state: Mutex::new(Held {
                snapshot: JobSnapshot {
                    id,
                    kind: spec.kind.clone(),
                    options: spec.options,
                    state: JobState::Queued,
                    progress: Progress::default(),
                    question: None,
                    asked: 0,
                    skipped: 0,
                    failures: Vec::new(),
                    report: None,
                    resumable: false,
                    batch: batch.map(|batch| batch.id),
                },
                pending: None,
                password: None,
            }),
            done: watch::Sender::new(false),
            sink,
        }
    }

    pub(crate) fn list(&self) -> crate::QueueListId {
        self.list.load(Ordering::Relaxed)
    }

    pub(crate) fn set_list(&self, list: crate::QueueListId) {
        self.list.store(list, Ordering::Relaxed);
    }

    /// Notes that the job ends because the virus check was switched off (`scan.rs`).
    pub(crate) fn switch_off(&self) {
        self.switched_off.store(true, Ordering::SeqCst);
    }

    /// Why a check that was stopped left files out.
    pub(crate) fn stopped_by(&self) -> rc_scan::Reason {
        if self.switched_off.load(Ordering::SeqCst) {
            rc_scan::Reason::SwitchedOff
        } else {
            rc_scan::Reason::Cancelled
        }
    }

    fn held(&self) -> MutexGuard<'_, Held> {
        self.state.lock_or_recover("shared.state")
    }

    /// The job as callers see it: a paused job that is not waiting on a question reads
    /// `paused`.
    pub(crate) fn snapshot(&self) -> JobSnapshot {
        let mut snapshot = self.held().snapshot.clone();
        snapshot.state = self.shown(snapshot.state);
        snapshot
    }

    /// Whether the job is over, without a copy of its snapshot.
    pub(crate) fn is_finished(&self) -> bool {
        self.held().snapshot.state.is_finished()
    }

    /// The state and the progress of [`JobShared::snapshot`], without a copy of the rest - the
    /// sources, the failures, the report (RC-080-45).
    pub(crate) fn progress(&self) -> (JobState, Progress) {
        let (state, progress) = {
            let held = self.held();
            (held.snapshot.state, held.snapshot.progress.clone())
        };
        (self.shown(state), progress)
    }

    /// `state` as callers see it: a busy job that is paused reads `paused`.
    fn shown(&self, state: JobState) -> JobState {
        let busy = matches!(
            state,
            JobState::Queued | JobState::Counting | JobState::Running
        );
        if busy && self.control.is_paused() {
            JobState::Paused
        } else {
            state
        }
    }

    pub(crate) fn update<R>(&self, change: impl FnOnce(&mut JobSnapshot) -> R) -> R {
        change(&mut self.held().snapshot)
    }

    /// Sends an event; never under the lock, so the sink may call back into the queue.
    pub(crate) fn emit(&self, change: JobChange) {
        (self.sink)(JobEvent {
            job: self.id,
            change,
        });
    }

    /// Puts up `question`; its number, and the receiver that gets the answer.
    pub(crate) fn ask(&self, question: Question) -> (u64, oneshot::Receiver<Answer>) {
        let (sender, receiver) = oneshot::channel();
        let mut held = self.held();
        let number = held.put_up(question);
        held.pending = Some(sender);
        (number, receiver)
    }

    /// Puts up the password question `question`; its number, and the receiver that gets the
    /// password, or `None`.
    pub(crate) fn ask_password(
        &self,
        question: Question,
    ) -> (u64, oneshot::Receiver<Option<ArchivePassword>>) {
        let (sender, receiver) = oneshot::channel();
        let mut held = self.held();
        let number = held.put_up(question);
        held.password = Some(sender);
        (number, receiver)
    }

    /// Hands a typed password (or `None`, skip the archive) to the job waiting for one.
    pub(crate) fn answer_password(
        &self,
        password: Option<ArchivePassword>,
    ) -> Result<(), OpsError> {
        let refused = OpsError::NoQuestion { job: self.id };
        let mut held = self.held();
        if !matches!(held.snapshot.question, Some(Question::Password { .. })) {
            return Err(refused);
        }
        let sender = held.password.take().ok_or(refused)?;
        sender
            .send(password)
            .map_err(|_| OpsError::NoQuestion { job: self.id })
    }

    /// Takes the question down after it was answered or the job was cancelled.
    pub(crate) fn settle(&self) {
        let mut held = self.held();
        held.snapshot.question = None;
        held.pending = None;
        held.password = None;
        if held.snapshot.state == JobState::Waiting {
            held.snapshot.state = JobState::Running;
        }
    }

    /// Hands `answer` to the waiting job; with a `number` only to that question of its, any other
    /// one stays open.
    /// A typed name is checked first: a bad one is refused and the question stays open, as it
    /// does for `Compare`.
    pub(crate) fn answer(&self, number: Option<u64>, answer: Answer) -> Result<(), OpsError> {
        let mut held = self.held();
        let refused = OpsError::NoQuestion { job: self.id };
        let meant = number.is_none_or(|number| number == held.snapshot.asked);
        let fits = held
            .snapshot
            .question
            .as_ref()
            .is_some_and(|question| answer.fits(question));
        if !(meant && fits) {
            return Err(refused);
        }
        match &answer {
            Answer::RenameTo { name } => check_name(name)?,
            Answer::Compare if held.pending.is_some() => return Ok(()),
            _ => {}
        }
        let Some(sender) = held.pending.take() else {
            return Err(refused);
        };
        sender.send(answer).map_err(|_| refused)
    }

    /// Records the end, announces it and wakes [`crate::Queue::wait`].
    pub(crate) fn finish(&self, outcome: Result<(), Stop>, progress: Option<Progress>) {
        let state = match &outcome {
            Ok(()) => JobState::Completed,
            Err(Stop::Cancelled) => JobState::Cancelled,
            Err(Stop::Failed(_)) => JobState::Failed,
        };
        let progress = {
            let mut held = self.held();
            let snapshot = &mut held.snapshot;
            snapshot.state = state;
            snapshot.question = None;
            if let Some(progress) = progress {
                snapshot.progress = progress;
            }
            snapshot.progress.current = None;
            snapshot.progress.file_bytes_done = 0;
            snapshot.progress.file_bytes_total = 0;
            snapshot.progress.bytes_per_second = 0;
            snapshot.progress.eta_seconds = None;
            if let Err(Stop::Failed(failure)) = outcome {
                snapshot.failures.push(*failure);
            }
            held.pending = None;
            held.password = None;
            held.snapshot.progress.clone()
        };
        self.emit(JobChange::Progress { progress });
        self.emit(JobChange::Finished { state });
        self.done.send_replace(true);
    }

    /// How the job ends when its code panicked at `at` (RC-130-80): as after a failing file, nobody
    /// asked, so `on_error: cancel` stops the jobs of its batch too.
    pub(crate) fn panicked(&self, at: &VfsPath) -> Stop {
        if self.update(|snapshot| snapshot.options.on_error) == ErrorPolicy::Cancel {
            self.cancel_siblings();
        }
        Stop::Failed(Box::new(Failure::new(at, &OpsError::JobPanicked)))
    }

    /// Wakes whoever waits for the end, when a panicking event sink kept [`JobShared::finish`]
    /// from it.
    pub(super) fn wake(&self) {
        self.done.send_replace(true);
    }

    /// Resolves once the job has finished.
    pub(crate) async fn finished(&self) {
        let mut done = self.done.subscribe();
        let _ = done.wait_for(|done| *done).await;
    }
}
