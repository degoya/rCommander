//! Where a tile's time goes (RC-120-48): the measurement of `scripts/perf.sh --thumbnails`
//! (`load_measure_tests.rs`) splits a screen's loads into the disk cache's lookup, the reading of
//! the file, the decoding, the scaling and the disk cache's write. The loader marks each part
//! with [`start`] and [`end`]; only a test build counts them, the program itself reads no clock
//! for it.

/// One part of a tile's load.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    /// The disk cache asked for the tile: a miss on a first visit, the whole load after it.
    DiskRead,
    /// The file opened and read whole through the engine.
    Read,
    /// The header and the pixels decoded - a JPEG at a fraction of its size.
    Decode,
    /// The decoded pixels fitted into the tile.
    Scale,
    /// The tile encoded and written to the disk cache, and the cache's trim when it is due.
    DiskWrite,
}

/// When a part began.
pub struct Started {
    #[cfg(test)]
    at: std::time::Instant,
}

/// A part begins now.
pub fn start() -> Started {
    Started {
        #[cfg(test)]
        at: std::time::Instant::now(),
    }
}

/// The part that began at `started` was `stage` and is over.
pub fn end(stage: Stage, started: Started) {
    #[cfg(test)]
    counted::add(stage, started.at.elapsed());
    #[cfg(not(test))]
    let _ = (stage, started);
}

/// `work` as one part.
pub fn timed<T>(stage: Stage, work: impl FnOnce() -> T) -> T {
    let started = start();
    let done = work();
    end(stage, started);
    done
}

/// The parts counted in this process, for the measurement.
#[cfg(test)]
pub mod counted {
    use std::{
        sync::atomic::{AtomicU64, Ordering},
        time::Duration,
    };

    use super::Stage;

    /// Every stage, in the order of a load.
    pub const ALL: [Stage; 5] = [
        Stage::DiskRead,
        Stage::Read,
        Stage::Decode,
        Stage::Scale,
        Stage::DiskWrite,
    ];

    static NANOS: [AtomicU64; ALL.len()] = [const { AtomicU64::new(0) }; ALL.len()];
    static TIMES: [AtomicU64; ALL.len()] = [const { AtomicU64::new(0) }; ALL.len()];

    pub(super) fn add(stage: Stage, took: Duration) {
        let nanos = u64::try_from(took.as_nanos()).unwrap_or(u64::MAX);
        NANOS[stage as usize].fetch_add(nanos, Ordering::Relaxed);
        TIMES[stage as usize].fetch_add(1, Ordering::Relaxed);
    }

    /// What `stage` took in all since the process began - summed over the loads, which run
    /// beside each other - and how often it ran.
    pub fn of(stage: Stage) -> (Duration, u64) {
        (
            Duration::from_nanos(NANOS[stage as usize].load(Ordering::Relaxed)),
            TIMES[stage as usize].load(Ordering::Relaxed),
        )
    }
}

#[cfg(test)]
#[path = "stages_tests.rs"]
mod tests;
