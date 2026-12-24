//! Lent secrets on their way back (`checkin`, RC-100-38, RC-130-11).
//!
//! Every return is a task of its own: they run beside each other, and a caller that is given up
//! breaks none off. One the source refuses, or that finds no source, stays owed, in memory: it is
//! tried again before the next checkout from that source, after a while ([`RETRY_FIRST`], then
//! twice as long each time) and as rCommander ends; the window says so once
//! ([`EngineEvent::LeaseNotReturned`]). One whose end has passed is forgotten: the system took it
//! back itself.

use std::{
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use tokio::{runtime::Handle, sync::Notify, task::JoinHandle};

use super::leases::{Returned, unix_now};
use crate::recover::{LockOrRecover as _, LogPanic as _};
use crate::{Engine, EngineEvent, Inner};

/// How long after a refused return the first try again comes by itself.
pub(super) const RETRY_FIRST: Duration = Duration::from_secs(60);
/// The longest time between two tries.
const RETRY_LONGEST: Duration = Duration::from_secs(60 * 60);
/// The most leases kept to be tried again; the oldest is forgotten first.
const MAX_OWED: usize = 256;

/// What is still to be given back.
#[derive(Default)]
pub(crate) struct Returns {
    owed: Mutex<Owed>,
    under_way: Arc<UnderWay>,
}

#[derive(Default)]
struct Owed {
    leases: Vec<Returned>,
    /// Whether a task tries them again after a while.
    watched: bool,
}

/// Counts the checkouts and returns that run, for the end of rCommander to wait for.
#[derive(Default)]
struct UnderWay {
    count: AtomicUsize,
    none: Notify,
}

/// One of them, while it lives.
pub(super) struct Step(Arc<UnderWay>);

impl Drop for Step {
    fn drop(&mut self) {
        if self.0.count.fetch_sub(1, Ordering::SeqCst) == 1 {
            self.0.none.notify_waiters();
        }
    }
}

impl Returns {
    pub(super) fn begin(&self) -> Step {
        self.under_way.count.fetch_add(1, Ordering::SeqCst);
        Step(Arc::clone(&self.under_way))
    }

    /// Waits until nothing is under way.
    async fn finished(&self) {
        loop {
            let none = self.under_way.none.notified();
            tokio::pin!(none);
            // Listening before the look: a step that ends in between is not missed.
            none.as_mut().enable();
            if self.under_way.count.load(Ordering::SeqCst) == 0 {
                return;
            }
            none.await;
        }
    }

    /// Keeps `lease` to be tried again; whether a task has to be started for it.
    fn owe(&self, lease: Returned) -> bool {
        let mut owed = self.owed.lock_or_recover("leases.owed");
        if owed.leases.len() >= MAX_OWED {
            let forgotten = owed.leases.remove(0);
            tracing::warn!(
                source = %forgotten.source,
                "too many lent secrets wait to be given back; the oldest is no longer tried"
            );
        }
        owed.leases.push(lease);
        !std::mem::replace(&mut owed.watched, true)
    }

    /// Takes out what is owed to `source`, or to all of them.
    fn take(&self, source: Option<&str>) -> Vec<Returned> {
        let mut owed = self.owed.lock_or_recover("leases.owed");
        let of = |lease: &mut Returned| source.is_none_or(|source| lease.source == source);
        owed.leases.extract_if(.., of).collect()
    }

    /// Whether anything is owed still; when not, the task that asks ends.
    fn goes_on(&self) -> bool {
        let mut owed = self.owed.lock_or_recover("leases.owed");
        owed.watched = !owed.leases.is_empty();
        owed.watched
    }

    /// How many leases are owed.
    #[cfg(test)]
    pub(crate) fn owed(&self) -> usize {
        self.owed.lock_or_recover("leases.owed").leases.len()
    }
}

impl Engine {
    /// Gives `leases` back, all at once, and waits for it.
    pub(super) async fn give_back(&self, leases: Vec<Returned>) {
        let runtime = Handle::current();
        let returns: Vec<_> = leases
            .into_iter()
            .map(|lease| self.start_return(&runtime, lease))
            .collect();
        for returned in returns {
            let _ = returned.await.log_panic("engine.lease_return");
        }
    }

    /// Starts giving `lease` back on `runtime`.
    pub(super) fn start_return(&self, runtime: &Handle, lease: Returned) -> JoinHandle<()> {
        let under_way = self.inner.remotes.leases.returns.begin();
        let engine = self.clone();
        runtime.spawn(async move {
            let _under_way = under_way;
            Box::pin(engine.return_lease(lease)).await;
        })
    }

    /// One `checkin`; what fails stays owed.
    async fn return_lease(&self, mut lease: Returned) {
        let loaded = match &lease.lender {
            // Never one the person removed or switched off meanwhile.
            Some(lender) if self.source_package(&lease.source).await.is_ok() => {
                Ok(Arc::clone(lender))
            }
            _ => self.load_source(&lease.source).await.map(Arc::new),
        };
        let code = match loaded {
            Ok(source) => match source.checkin(&lease.lease_id).await {
                Ok(()) => return,
                Err(_) => "plugin_failed",
            },
            Err(error) => error.code(),
        };
        tracing::warn!(code, "a lent secret could not be given back");
        if lease.expires.is_some_and(|end| end <= unix_now()) {
            return;
        }
        if !std::mem::replace(&mut lease.failed_before, true) {
            self.publish(EngineEvent::LeaseNotReturned {
                name: lease.name.clone(),
            });
        }
        if self.inner.remotes.leases.returns.owe(lease) {
            tokio::spawn(settle_later(Arc::downgrade(&self.inner)));
        }
    }

    /// Tries again to give back what `source`, or every one, refused before.
    pub(super) async fn settle_owed(&self, source: Option<&str>) {
        let owed = self.inner.remotes.leases.returns.take(source);
        self.give_back(owed).await;
    }

    /// Gives back every lease `source` holds out and what it is still owed, before its address or
    /// its access changes, or it is switched off, removed or replaced by another version.
    pub(crate) async fn return_leases_of(&self, source: &str) {
        let mut leases = self.inner.remotes.leases.take_from(source);
        leases.extend(self.inner.remotes.leases.returns.take(Some(source)));
        self.give_back(leases).await;
    }

    /// Gives back every lease held out and what is still owed, before no source runs any more: the
    /// plugins are switched off all at once (RC-130-30).
    pub(crate) async fn return_held_leases(&self) {
        let book = &self.inner.remotes.leases;
        let mut leases = book.take_held();
        leases.extend(book.returns.take(None));
        self.give_back(leases).await;
    }

    /// The last step as rCommander ends: every lease held or owed is given back, all at once, and
    /// what a login under way is still lent; beside it the transfers of plugins' trees end
    /// (RC-130-09, `plugins/filesystem/ending.rs`).
    pub async fn return_all_leases(&self) {
        let leases = async {
            let book = &self.inner.remotes.leases;
            let mut leases = book.take_all();
            leases.extend(book.returns.take(None));
            self.give_back(leases).await;
            book.returns.finished().await;
        };
        tokio::join!(leases, self.end_plugin_trees());
    }
}

/// Tries what is owed again after a while, until nothing is or the engine is gone.
async fn settle_later(inner: Weak<Inner>) {
    let mut wait = RETRY_FIRST;
    loop {
        tokio::time::sleep(wait).await;
        let Some(inner) = inner.upgrade() else {
            return;
        };
        let engine = Engine { inner };
        engine.settle_owed(None).await;
        if !engine.inner.remotes.leases.returns.goes_on() {
            return;
        }
        wait = (wait * 2).min(RETRY_LONGEST);
    }
}
