//! How much loads at once (RC-120-48). A tile's decode is one thread's work, so the loads take
//! as many turns as the machine has cores to spare - never more than [`MOST_AT_ONCE`] - and
//! what they hold together is bounded apart from their number:
//!
//! - the files read whole and not yet decoded, [`FILES_MIB`] in all: eight photos of a camera
//!   beside each other, a file larger than that alone;
//! - the decoders' working memory, [`WORK_BYTES`] in all ([`Budget`]): a photo decoded at an
//!   eighth of its sides needs a few MiB, a picture decoded whole its every pixel, and one that
//!   needs more than the whole budget decodes alone;
//! - Explorer's handlers, another program's code, [`FOREIGN_AT_ONCE`] as before.
//!
//! Until then two tiles loaded at a time whatever they were: at worst two files of 256 MiB and
//! two pictures of the picture limit decoded whole, at best an eighth of the cores at work.

use std::{
    num::NonZero,
    sync::{Arc, Condvar, Mutex},
};

use tokio::sync::{OwnedSemaphorePermit, Semaphore};

use crate::recover::{LockOrRecover as _, recovered};

/// The fewest turns: two, as it was, on a machine of one or two cores too.
const FEWEST_AT_ONCE: usize = 2;
/// The most turns, whatever the cores: each is a blocking thread and a file in memory.
pub const MOST_AT_ONCE: usize = 8;
/// The files in memory at once, read whole and waiting for or in their decode, in MiB.
const FILES_MIB: u32 = 64;
/// The decoders' working memory at once: two 24 MP pictures decoded whole as RGBA, as two at a
/// time had it.
const WORK_BYTES: u64 = 256 * 1024 * 1024;
/// Explorer's handlers called at once.
pub const FOREIGN_AT_ONCE: usize = 2;

/// The turns on this machine: its cores but one, which stays the window's.
pub fn at_once() -> usize {
    turns_for(std::thread::available_parallelism().map_or(1, NonZero::get))
}

fn turns_for(cores: usize) -> usize {
    cores.saturating_sub(1).clamp(FEWEST_AT_ONCE, MOST_AT_ONCE)
}

/// What the loads of one window share.
#[derive(Debug)]
pub struct Gate {
    turns: Arc<Semaphore>,
    #[cfg(test)]
    at_once: usize,
    files: Arc<Semaphore>,
    foreign: Arc<Semaphore>,
    work: Budget,
}

impl Gate {
    /// A gate of `at_once` turns, within [`MOST_AT_ONCE`].
    pub fn new(at_once: usize) -> Self {
        let at_once = at_once.clamp(1, MOST_AT_ONCE);
        Self {
            turns: Arc::new(Semaphore::new(at_once)),
            #[cfg(test)]
            at_once,
            files: Arc::new(Semaphore::new(FILES_MIB as usize)),
            foreign: Arc::new(Semaphore::new(FOREIGN_AT_ONCE)),
            work: Budget::new(WORK_BYTES),
        }
    }

    /// The gate for this machine's cores.
    pub fn for_this_machine() -> Self {
        Self::new(at_once())
    }

    /// The loads and disk cache writes that run at once.
    #[cfg(test)]
    pub fn at_once(&self) -> usize {
        self.at_once
    }

    /// The turns: a load holds one from its start to its tile, or to the tile's write.
    pub fn turns(&self) -> &Arc<Semaphore> {
        &self.turns
    }

    /// Room for a file of `bytes` read whole, held until the answer is dropped; a file above
    /// the whole room waits for all of it. `None` when the gate is closed.
    pub async fn file(&self, bytes: u64) -> Option<OwnedSemaphorePermit> {
        let mib = bytes.div_ceil(1024 * 1024).clamp(1, u64::from(FILES_MIB));
        let mib = u32::try_from(mib).ok()?;
        Arc::clone(&self.files).acquire_many_owned(mib).await.ok()
    }

    /// A call of Explorer's handlers, held until the answer is dropped.
    pub async fn foreign(&self) -> Option<OwnedSemaphorePermit> {
        Arc::clone(&self.foreign).acquire_owned().await.ok()
    }

    /// The decoders' working memory.
    pub fn work(&self) -> &Budget {
        &self.work
    }

    /// Waits until no load and no write to the disk cache holds a turn.
    #[cfg(test)]
    pub async fn settled(&self) {
        let all = u32::try_from(self.at_once).expect("a few turns");
        let _turns = self.turns.acquire_many(all).await.expect("the gate");
    }
}

/// Bytes of working memory shared by the decodes, which run on blocking threads: a decode takes
/// what it will hold before it allocates it and waits - blocking - while that does not fit.
#[derive(Debug)]
pub struct Budget {
    most: u64,
    held: Mutex<u64>,
    freed: Condvar,
}

/// Bytes taken from a [`Budget`], given back when dropped.
#[derive(Debug)]
pub struct Held<'a> {
    budget: &'a Budget,
    bytes: u64,
}

impl Budget {
    pub fn new(most: u64) -> Self {
        Self {
            most,
            held: Mutex::new(0),
            freed: Condvar::new(),
        }
    }

    /// Waits until `bytes` fit beside what the other decodes hold and takes them. A need above
    /// the whole budget takes all of it: that decode runs alone. Blocks: never on the window's
    /// thread, nor on a thread of the runtime.
    pub fn take(&self, bytes: u64) -> Held<'_> {
        let bytes = bytes.min(self.most);
        let mut held = self.held.lock_or_recover("thumbnails.budget");
        while held.saturating_add(bytes) > self.most {
            held = self
                .freed
                .wait(held)
                .unwrap_or_else(|poisoned| recovered(poisoned, "thumbnails.budget"));
        }
        *held += bytes;
        Held {
            budget: self,
            bytes,
        }
    }

    /// The bytes taken now.
    #[cfg(test)]
    pub fn held(&self) -> u64 {
        *self.held.lock_or_recover("thumbnails.budget")
    }
}

impl Drop for Held<'_> {
    fn drop(&mut self) {
        let mut held = self.budget.held.lock_or_recover("thumbnails.budget");
        *held = held.saturating_sub(self.bytes);
        drop(held);
        self.budget.freed.notify_all();
    }
}

#[cfg(test)]
#[path = "gate_tests.rs"]
mod tests;
