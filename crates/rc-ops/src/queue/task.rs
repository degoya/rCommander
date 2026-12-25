//! A job's task: its turn in the lane, the work, the end; a transfer is kept by the store from
//! its submission until it is over (RC-060-07), so a job still waiting for its turn is back after
//! a restart too (RC-080-04).
//!
//! A panic ends the job as failed (RC-130-80). One in its work is an end like any other failure:
//! the record goes, the files that arrived are handed over ([`work`]). One in the queue's own steps
//! around it ends in [`watched`]; the record stays then, so a transfer that never began is offered
//! again after a restart, paused.

use std::{future::Future, sync::Arc};

use rc_vfs::VfsPath;
use tokio::sync::oneshot;

use super::{JobShared, lanes::Turn};
use crate::recover::LogPanic as _;
use crate::{
    Arrived, JobChange, JobKind, JobSpec, JobState, NewFiles,
    caught::caught,
    persist::{TransferStore, is_kept},
    runner::{Runner, Setup, Stop},
};

/// The turn of a job in its lane: `Some(None)` without a lane - once its list lets it start -,
/// `None` when the job was cancelled or removed while it waited.
pub(super) async fn take_turn(
    job: &JobShared,
    lane: Option<(Turn, oneshot::Receiver<()>)>,
) -> Option<Option<Turn>> {
    match lane {
        // A lane holds a stopped list's jobs back itself (`lanes.rs`).
        None => job.control.released().await.ok().map(|()| None),
        Some((turn, ready)) => tokio::select! {
            biased;
            () = job.control.cancelled() => None,
            // The lane drops a sender only by sending the turn.
            _ = ready => Some(Some(turn)),
        },
    }
}

/// `work`, the whole task of `job`. Whatever panics in it, the job is over afterwards and whoever
/// waits for it is answered; the unwinding has given its turn back. A task dropped at the end of
/// the runtime ends nothing.
pub(super) async fn watched(
    job: Arc<JobShared>,
    new_files: Option<Arc<dyn NewFiles>>,
    work: impl Future<Output = ()>,
) {
    if caught(work).await.log_panic("ops.job").is_ok() {
        return;
    }
    // The event sink is called again here, and may be what panicked.
    let end = async {
        if !job.is_finished() {
            let stop = job.panicked(&place(&job.snapshot().kind));
            job.finish(Err(stop), None);
        }
    };
    let _ = caught(end).await.log_panic("ops.job_end");
    job.wake();
    // It may be the last of its batch: the others' files wait for it.
    let _ = caught(hand_over(&job, new_files, None))
        .await
        .log_panic("ops.new_files");
}

/// Where a panic is shown when no file was at work.
fn place(kind: &JobKind) -> VfsPath {
    kind.lane().cloned().unwrap_or_else(|| VfsPath::local(""))
}

/// The job is over: its record goes. A store that panics costs no more than that.
pub(super) async fn forget(store: Option<&Arc<dyn TransferStore>>, record: Option<i64>) {
    if let (Some(store), Some(record)) = (store, record) {
        let _ = caught(store.forget(record))
            .await
            .log_panic("ops.transfer_store");
    }
}

/// One job's task: its turn, the work, the end. The turn is held until the task ends, when the
/// lane passes to the next waiting job.
pub(super) async fn run(
    job: Arc<JobShared>,
    kind: JobKind,
    lane: Option<(Turn, oneshot::Receiver<()>)>,
    mut setup: Setup,
) {
    keep(&kind, &mut setup).await;
    let Some(turn) = take_turn(&job, lane).await else {
        // A job cancelled or removed while it waited never starts, and is not kept.
        forget(setup.resume.store.as_ref(), setup.resume.record).await;
        crate::scan::never_began(&job);
        job.finish(Err(Stop::Cancelled), None);
        hand_over(&job, setup.new_files, None).await;
        return;
    };
    work(job, kind, turn, setup).await;
}

/// Records a transfer with the store, once: a submitted job when it is accepted, a loaded one
/// when its turn comes; a restored one has its record already. A job of a batch is kept with it.
pub(super) async fn keep(kind: &JobKind, setup: &mut Setup) {
    if setup.resume.record.is_some() || !is_kept(kind) {
        return;
    }
    if let Some(store) = setup.resume.store.clone() {
        let spec = JobSpec {
            kind: kind.clone(),
            options: setup.options,
        };
        let batch = setup.job.batch.as_ref().map(|batch| batch.id);
        let saved = caught(store.save_in(&spec, batch, &setup.resume.servers)).await;
        setup.resume.record = saved.log_panic("ops.transfer_store").ok().flatten();
    }
}

/// The work of a job whose turn has come; a kept transfer's record goes once it is over.
pub(super) async fn work(job: Arc<JobShared>, kind: JobKind, turn: Option<Turn>, mut setup: Setup) {
    job.update(|snapshot| snapshot.state = JobState::Counting);
    job.emit(JobChange::Started);
    keep(&kind, &mut setup).await;
    let store = setup.resume.store.clone().filter(|_| is_kept(&kind));
    let record = setup.resume.record;
    let mut runner = Runner::new(setup);
    let outcome = match caught(runner.run(&kind)).await.log_panic("ops.job") {
        Ok(outcome) => outcome,
        Err(_) => {
            let at = runner.progress.current.clone();
            Err(job.panicked(&at.unwrap_or_else(|| place(&kind))))
        }
    };
    forget(store.as_ref(), record).await;
    job.finish(outcome, Some(runner.progress));
    drop(turn);
    hand_over(&job, runner.new_files, runner.arrived).await;
}

/// The job is over: what its operation brought to this computer goes to `hook`, once the last of
/// its jobs is over too (`arrivals.rs`). Every end of a job comes here, one without files as well:
/// it may be the last of its operation.
pub(super) async fn hand_over(
    job: &JobShared,
    hook: Option<Arc<dyn NewFiles>>,
    mine: Option<Arrived>,
) {
    let all = match &job.batch {
        Some(batch) => batch.gather(job.id, mine),
        None => mine,
    };
    if let (Some(hook), Some(all)) = (hook, all)
        && !all.is_empty()
    {
        hook.arrived(all).await;
    }
}
