//! The stores of one tree and who gets one next (`docs/plugins.md`, "Stores").
//!
//! At most the manifest's `max_concurrent` stores live at once, and a call takes one for itself.
//! Where all are taken the calls wait, listings and other short calls before transfers, so a panel
//! gets its turn between two windows of a large file. A store that is given back stays for the
//! next call and ends [`Times::idle`] after its last one; one that a call closed - a trap, a limit
//! - or whose cancel flag went up is not taken again.
//!
//! A write that failed may have left something at a server that the plugin could not take back then.
//! Such a store owes a last look: one `stat` of the root before it ends, with which the plugin tries
//! once more ([`Pool::settle`]). A store that may send nothing any more ends without it.
//!
//! A tree ends with its plugin ([`Pool::end`]): the running calls are stopped, the waiting ones and
//! every later one fail.

use std::{
    collections::VecDeque,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use rc_plugin_host::{Asker, NobodyAsks};
use rc_plugin_types::Failure;
use tokio::{sync::oneshot, time::Instant};

use super::{
    call::Refusal,
    errors::gone,
    store::{Opener, Store},
};
use crate::recover::LockOrRecover as _;

/// Which waiting call goes first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Urgency {
    /// A listing, a look at an entry, a small change.
    Short,
    /// A window of a file read.
    Transfer,
    /// A file written: waits as a transfer does, and what it began at a server is taken back.
    Write,
}

/// How long things may take; the tests shorten them.
#[derive(Debug, Clone, Copy)]
pub(super) struct Times {
    /// How long a store nobody uses is kept.
    pub(super) idle: Duration,
    /// How long a call nobody waits for any more may still run before it is stopped by force, which
    /// ends its store.
    pub(super) grace: Duration,
    /// How long the last look of a store may take.
    pub(super) last_look: Duration,
}

impl Default for Times {
    fn default() -> Self {
        Self {
            idle: Duration::from_secs(60),
            grace: Duration::from_secs(5),
            last_look: Duration::from_secs(10),
        }
    }
}

struct Idle {
    store: Box<dyn Store>,
    cancel: Arc<AtomicBool>,
    since: Instant,
    owes: bool,
}

/// A store in use.
struct Running {
    urgency: Urgency,
    cancel: Arc<AtomicBool>,
}

#[derive(Default)]
struct Seats {
    /// Places taken, by a running call or one that opens its store.
    busy: usize,
    idle: Vec<Idle>,
    short: VecDeque<oneshot::Sender<Seat>>,
    transfers: VecDeque<oneshot::Sender<Seat>>,
    running: Vec<Running>,
    /// Counts the renewals: a store made before one is not kept.
    generation: u64,
    ended: bool,
    /// Whether a task waits for the idle stores' end.
    watched: bool,
}

pub(super) struct Pool {
    pub(super) opener: Arc<dyn Opener>,
    limit: usize,
    pub(super) times: Times,
    seats: Mutex<Seats>,
}

impl Pool {
    pub(super) fn new(opener: Arc<dyn Opener>, limit: usize, times: Times) -> Arc<Self> {
        Arc::new(Self {
            opener,
            limit: limit.max(1),
            times,
            seats: Mutex::default(),
        })
    }

    fn lock(&self) -> MutexGuard<'_, Seats> {
        self.seats.lock_or_recover("trees.seats")
    }

    /// A store for one call, once there is one to have.
    pub(super) async fn take(self: &Arc<Self>, urgency: Urgency) -> Result<Held, Refusal> {
        if self.opener.outdated() {
            self.retire();
        }
        let seat = self.seat(urgency).await?;
        let cancel = Arc::new(AtomicBool::new(false));
        let (kept, generation) = {
            let mut seats = self.lock();
            if seats.ended {
                return Err(gone().into());
            }
            let kept = seats.idle.pop();
            let flag = kept.as_ref().map_or(&cancel, |idle| &idle.cancel);
            let cancel = Arc::clone(flag);
            seats.running.push(Running { urgency, cancel });
            (kept, seats.generation)
        };
        let mut held = Held {
            store: None,
            cancel: kept
                .as_ref()
                .map_or(cancel, |idle| Arc::clone(&idle.cancel)),
            generation,
            urgency,
            owes: kept.as_ref().is_some_and(|idle| idle.owes),
            seat,
        };
        held.store = Some(match kept {
            Some(idle) => idle.store,
            None => self.opener.open(Arc::clone(&held.cancel)).await?,
        });
        Ok(held)
    }

    async fn seat(self: &Arc<Self>, urgency: Urgency) -> Result<Seat, Failure> {
        let waiting = {
            let mut seats = self.lock();
            if seats.ended {
                return Err(gone());
            }
            if seats.busy < self.limit {
                seats.busy += 1;
                None
            } else {
                let (turn, wait) = oneshot::channel();
                match urgency {
                    Urgency::Short => seats.short.push_back(turn),
                    Urgency::Transfer | Urgency::Write => seats.transfers.push_back(turn),
                }
                Some(wait)
            }
        };
        match waiting {
            None => Ok(Seat(Some(Arc::clone(self)))),
            // No turn comes any more once the tree ended.
            Some(wait) => wait.await.map_err(|_| gone()),
        }
    }

    /// Hands a place that is free now to the next call waiting.
    fn pass_on(self: &Arc<Self>) {
        loop {
            let next = {
                let mut seats = self.lock();
                match seats
                    .short
                    .pop_front()
                    .or_else(|| seats.transfers.pop_front())
                {
                    Some(next) => next,
                    None => {
                        seats.busy = seats.busy.saturating_sub(1);
                        return;
                    }
                }
            };
            match next.send(Seat(Some(Arc::clone(self)))) {
                Ok(()) => return,
                // That call was given up while it waited: the place is still to be had.
                Err(mut unused) => unused.0 = None,
            }
        }
    }

    /// The plugin's settings changed: the next stores are made with the new ones.
    pub(super) fn renew(&self) {
        self.opener.renew();
        self.retire();
    }

    /// No store made before is used for another call.
    pub(super) fn retire(&self) {
        let idle = {
            let mut seats = self.lock();
            seats.generation += 1;
            std::mem::take(&mut seats.idle)
        };
        drop(idle);
    }

    /// The plugin is gone: its stores end, the running calls are stopped.
    pub(super) fn end(&self) {
        let ended = {
            let mut seats = self.lock();
            seats.ended = true;
            for running in &seats.running {
                running.cancel.store(true, Ordering::Relaxed);
            }
            (
                std::mem::take(&mut seats.idle),
                std::mem::take(&mut seats.short),
                std::mem::take(&mut seats.transfers),
            )
        };
        drop(ended);
    }

    /// rCommander ends: what is read or written stops now, with the time to take back what it began
    /// at a server, and the stores that owe a last look have it. [`Pool::end`] follows.
    pub(super) fn leave(self: &Arc<Self>) {
        let owing = {
            let mut seats = self.lock();
            for running in &seats.running {
                if running.urgency != Urgency::Short {
                    running.cancel.store(true, Ordering::Relaxed);
                }
            }
            let (owing, kept) = std::mem::take(&mut seats.idle)
                .into_iter()
                .partition::<Vec<_>, _>(|idle| idle.owes);
            seats.idle = kept;
            owing
        };
        for idle in owing {
            self.settle(idle.store, idle.cancel);
        }
    }

    /// Gives `store` its last look, in a task of its own, and lets it go.
    fn settle(self: &Arc<Self>, mut store: Box<dyn Store>, cancel: Arc<AtomicBool>) {
        {
            let mut seats = self.lock();
            if seats.ended {
                return;
            }
            // The call that was stopped is over.
            cancel.store(false, Ordering::Relaxed);
            seats.running.push(Running {
                urgency: Urgency::Short,
                cancel: Arc::clone(&cancel),
            });
        }
        let pool = Arc::clone(self);
        tokio::spawn(async move {
            let nobody = Arc::new(NobodyAsks) as Arc<dyn Asker>;
            let look = store.stat(&nobody, "/");
            // What it answers changes nothing: the plugin logs what it could not take back.
            let _ = tokio::time::timeout(pool.times.last_look, look).await;
            drop(store);
            pool.over(&cancel);
        });
    }

    /// The store of `cancel` is not in use any more.
    fn over(&self, cancel: &Arc<AtomicBool>) {
        self.lock()
            .running
            .retain(|running| !Arc::ptr_eq(&running.cancel, cancel));
    }

    /// Whether no call runs or waits.
    pub(super) fn idle(&self) -> bool {
        let seats = self.lock();
        seats.busy == 0 && seats.running.is_empty()
    }

    /// Ends the idle stores as their time comes, in one task while there are any.
    fn watch(self: &Arc<Self>) {
        if std::mem::replace(&mut self.lock().watched, true) {
            return;
        }
        let pool = Arc::downgrade(self);
        let idle = self.times.idle;
        tokio::spawn(async move {
            while let Some(pool) = pool.upgrade() {
                let (over, next) = {
                    let mut seats = pool.lock();
                    let now = Instant::now();
                    let (over, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut seats.idle)
                        .into_iter()
                        .partition(|store| now.duration_since(store.since) >= idle);
                    let next = kept.iter().map(|store| store.since + idle).min();
                    seats.idle = kept;
                    seats.watched = next.is_some();
                    (over, next)
                };
                for idle in over {
                    if idle.owes {
                        pool.settle(idle.store, idle.cancel);
                    }
                }
                drop(pool);
                match next {
                    Some(next) => tokio::time::sleep_until(next).await,
                    None => return,
                }
            }
        });
    }
}

/// One place among the stores; dropped, the next call gets it. Empty once it went on.
struct Seat(Option<Arc<Pool>>);

impl Drop for Seat {
    fn drop(&mut self) {
        if let Some(pool) = self.0.take() {
            pool.pass_on();
        }
    }
}

/// A store in one call's hands. Dropped without [`Held::give_back`], the store ends.
pub(super) struct Held {
    store: Option<Box<dyn Store>>,
    pub(super) cancel: Arc<AtomicBool>,
    generation: u64,
    urgency: Urgency,
    owes: bool,
    // Last: the place goes on once the store is let go.
    seat: Seat,
}

impl Held {
    pub(super) fn store(&mut self) -> &mut dyn Store {
        self.store
            .as_deref_mut()
            .expect("taken out only by give_back, which consumes it")
    }

    /// How the call ended: a write that failed owes a last look, and any call but a reading is one.
    pub(super) fn ended(&mut self, well: bool) {
        self.owes = match self.urgency {
            Urgency::Write => !well,
            Urgency::Short => false,
            Urgency::Transfer => self.owes,
        };
    }

    /// Keeps the store for the next call, where it still serves one.
    pub(super) fn give_back(mut self) {
        let Some(pool) = self.seat.0.clone() else {
            return;
        };
        let Some(store) = self.store.take() else {
            return;
        };
        if store.is_closed() {
            return;
        }
        if self.cancel.load(Ordering::Relaxed) {
            if self.owes && pool.lock().generation == self.generation {
                // The flag is the store's; this call's entry goes before the look has its own.
                pool.over(&self.cancel);
                let cancel = std::mem::take(&mut self.cancel);
                pool.settle(store, cancel);
            }
            return;
        }
        let unwanted = {
            let mut seats = pool.lock();
            if seats.ended || seats.generation != self.generation {
                Some(store)
            } else {
                seats.idle.push(Idle {
                    store,
                    cancel: Arc::clone(&self.cancel),
                    since: Instant::now(),
                    owes: self.owes,
                });
                None
            }
        };
        if unwanted.is_none() {
            pool.watch();
        }
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        if let Some(pool) = &self.seat.0 {
            pool.over(&self.cancel);
        }
    }
}

#[cfg(test)]
#[path = "pool_tests.rs"]
mod tests;
