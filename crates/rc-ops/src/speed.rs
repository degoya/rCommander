//! The speed limit of the transfers with servers (RC-130-83): one value for the whole queue, taken
//! from one account by every job that reads from or writes to a server.
//!
//! A stream moves at most a slice ([`SpeedLimit::slice`]), books it, and waits until the booking is
//! paid before its next one ([`Due`]). The bookings line up in the order they are made, so the jobs
//! take turns and none starves, and a slice is small enough that a slow limit never leaves a
//! connection silent for long. The account's lock is held for one booking, never across a wait. A
//! new limit lets every waiting stream go on at once, at the new pace.
//!
//! Which bytes are counted is `speed/way.rs`; the streams that wait are `speed/stream.rs`, the file
//! system that hands them out is `speed/vfs.rs`.

mod stream;
mod vfs;
mod way;

use std::{
    sync::{
        Mutex, MutexGuard,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use tokio::{sync::watch, time::Instant};

pub(crate) use way::Way;

use crate::recover::LockOrRecover as _;

/// The smallest limit there is, in bytes a second; a smaller one is raised to it. Slower, a server would take the pauses for a dead connection.
pub const MIN_SPEED_LIMIT: u64 = 32 * 1024;
/// How many slices a second's worth of the limit is cut into. So many streams at once still move
/// something every second, each of them.
const SLICES: u64 = 16;
/// What the account may be behind: a stream whose server was slow catches up by no more than this,
/// and a transfer after a rest starts with no larger burst.
const CREDIT: Duration = Duration::from_millis(200);

/// The queue's limit and its account.
#[derive(Debug)]
pub(crate) struct SpeedLimit {
    /// Bytes a second; 0 is no limit. All a stream looks at while there is none.
    rate: AtomicU64,
    /// Until when what was booked is paid.
    paid: Mutex<Option<Instant>>,
    /// Counts the changes of the limit; a change wakes who waits.
    changes: watch::Sender<u64>,
}

/// When a booking is paid, under the limit it was made with.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Due {
    at: Instant,
    change: u64,
}

impl Default for SpeedLimit {
    fn default() -> Self {
        Self {
            rate: AtomicU64::new(0),
            paid: Mutex::new(None),
            changes: watch::Sender::new(0),
        }
    }
}

impl SpeedLimit {
    /// Sets the limit in bytes a second, 0 for none; the same one again changes nothing.
    pub(crate) fn set(&self, rate: u64) {
        let rate = match rate {
            0 => 0,
            rate => rate.max(MIN_SPEED_LIMIT),
        };
        {
            let mut paid = self.paid();
            if self.rate.swap(rate, Ordering::Relaxed) == rate {
                return;
            }
            // What is booked under the old limit is not paid under the new one.
            *paid = Some(Instant::now());
        }
        self.changes.send_modify(|changes| *changes += 1);
    }

    /// The limit in bytes a second, 0 for none.
    pub(crate) fn rate(&self) -> u64 {
        self.rate.load(Ordering::Relaxed)
    }

    /// The most bytes one read or write moves; `None` without a limit.
    pub(crate) fn slice(&self) -> Option<usize> {
        match self.rate() {
            0 => None,
            rate => Some(usize::try_from(rate / SLICES).unwrap_or(usize::MAX)),
        }
    }

    /// Books `bytes` that were moved: when they are paid. `None` without a limit.
    fn book(&self, bytes: usize) -> Option<Due> {
        let rate = self.rate();
        if rate == 0 || bytes == 0 {
            return None;
        }
        let cost = Duration::from_secs_f64(bytes as f64 / rate as f64);
        let mut paid = self.paid();
        let now = Instant::now();
        let earliest = now.checked_sub(CREDIT).unwrap_or(now);
        let at = paid.map_or(now, |paid| paid.max(earliest)) + cost;
        *paid = Some(at);
        Some(Due {
            at,
            change: *self.changes.borrow(),
        })
    }

    /// Whether `due` is paid, or the limit it was booked under is gone.
    fn is_paid(&self, due: Due) -> bool {
        due.at <= Instant::now() || *self.changes.borrow() != due.change
    }

    /// Waits until [`SpeedLimit::is_paid`].
    async fn settled(&self, due: Due) {
        tokio::select! {
            () = tokio::time::sleep_until(due.at) => {}
            () = self.changed_since(due.change) => {}
        }
    }

    async fn changed_since(&self, change: u64) {
        let mut changes = self.changes.subscribe();
        // The sender is `self`: it is not gone while this waits.
        let _ = changes.wait_for(|now| *now != change).await;
    }

    fn paid(&self) -> MutexGuard<'_, Option<Instant>> {
        self.paid.lock_or_recover("speed.paid")
    }
}

#[cfg(test)]
#[path = "speed_tests.rs"]
mod tests;
