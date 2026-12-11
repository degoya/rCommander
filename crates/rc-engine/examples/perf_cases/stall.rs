//! How long the runtime's thread was held, for the tree's and the listing's cases (RC-100-88,
//! RC-080-70): the case runs on a current-thread runtime of a thread of its own
//! ([`on_one_thread`]), where a ticker ([`Stall`]) asks to wake every [`TICK`]. Nothing else can
//! run while a task holds that one thread, so how late the ticker wakes is how long the work
//! before it held the thread without a pause - a listing's flush (its sort, its merge, its copy
//! for the panel), a tree level sorted. The listing itself is read on the blocking pool and
//! holds no runtime thread.

use std::{
    error::Error,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use rc_recover::LogPanic as _;

/// How often the ticker asks to wake.
const TICK: Duration = Duration::from_millis(1);

/// A ticker on the current runtime and the longest time it woke late.
pub(super) struct Stall {
    /// The longest hold so far, in microseconds.
    longest_us: Arc<AtomicU64>,
    /// The holds longer than the budget given to [`Stall::watch`].
    over: Arc<AtomicU64>,
    stop: Arc<AtomicBool>,
}

impl Stall {
    /// Starts the ticker on the current runtime; a hold longer than `budget` is counted.
    pub(super) fn watch(budget: Duration) -> Self {
        let longest_us = Arc::new(AtomicU64::new(0));
        let over = Arc::new(AtomicU64::new(0));
        let stop = Arc::new(AtomicBool::new(false));
        tokio::spawn({
            let (longest_us, over, stop) = (
                Arc::clone(&longest_us),
                Arc::clone(&over),
                Arc::clone(&stop),
            );
            async move {
                while !stop.load(Ordering::Relaxed) {
                    let asked = Instant::now();
                    tokio::time::sleep(TICK).await;
                    let late = asked.elapsed().saturating_sub(TICK);
                    if late > budget {
                        over.fetch_add(1, Ordering::Relaxed);
                    }
                    let late = u64::try_from(late.as_micros()).unwrap_or(u64::MAX);
                    longest_us.fetch_max(late, Ordering::Relaxed);
                }
            }
        });
        Self {
            longest_us,
            over,
            stop,
        }
    }

    /// The longest hold so far, in milliseconds.
    pub(super) fn longest_ms(&self) -> f64 {
        self.longest_us.load(Ordering::Relaxed) as f64 / 1000.0
    }

    /// How many holds were longer than the budget.
    pub(super) fn over_budget(&self) -> u64 {
        self.over.load(Ordering::Relaxed)
    }
}

impl Drop for Stall {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// Runs `measure` on a current-thread runtime of a thread of its own, so that a [`Stall`] sees
/// every hold of the runtime's thread; `task` names the thread when it panics.
pub(super) fn on_one_thread<F, Fut>(task: &'static str, measure: F) -> Result<(), Box<dyn Error>>
where
    F: FnOnce() -> Fut + Send + 'static,
    Fut: Future<Output = Result<(), Box<dyn Error>>>,
{
    let thread = std::thread::spawn(move || -> Result<(), String> {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|error| error.to_string())?;
        runtime
            .block_on(measure())
            .map_err(|error| error.to_string())
    });
    thread
        .join()
        .log_panic(task)
        .map_err(|_| "the measurement panicked")??;
    Ok(())
}

/// Milliseconds since `started`.
pub(super) fn ms_since(started: Instant) -> f64 {
    started.elapsed().as_secs_f64() * 1000.0
}
