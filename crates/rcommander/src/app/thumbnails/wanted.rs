//! The tiles wanted now, which the loads look at when their turn comes: those on screen and
//! those of the line below, asked for ahead. A tile neither on screen nor ahead when its turn
//! comes is passed over, and the tiles on screen go first (RC-120-48): one asked for ahead gives
//! its turn back while a tile on screen still waits for one, so the picture a person looks at
//! never waits behind one they do not see yet.

use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};

use tokio::sync::{OwnedSemaphorePermit, Semaphore};

use super::key::ThumbKey;
use crate::recover::LockOrRecover as _;

/// Where a wanted tile stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rank {
    /// On screen.
    Shown,
    /// In the line below the screen.
    Ahead,
}

#[derive(Debug, Default)]
struct Screen {
    keys: Mutex<HashMap<ThumbKey, Rank>>,
    /// The loads of tiles on screen that wait for a turn.
    shown_waiting: AtomicUsize,
}

/// The tiles wanted now.
#[derive(Debug, Clone, Default)]
pub struct Wanted(Arc<Screen>);

/// A load of a tile on screen that waits for its turn, counted until it is dropped.
struct Waiting<'a>(&'a AtomicUsize);

impl Drop for Waiting<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

impl Wanted {
    /// `keys` are the tiles wanted now.
    pub fn set(&self, keys: HashMap<ThumbKey, Rank>) {
        *self.0.keys.lock_or_recover("thumbnails.wanted") = keys;
    }

    /// Where the tile of `key` stands; `None` when it is not wanted.
    pub fn rank(&self, key: &ThumbKey) -> Option<Rank> {
        let keys = self.0.keys.lock_or_recover("thumbnails.wanted");
        keys.get(key).copied()
    }

    fn waiting(&self) -> Waiting<'_> {
        self.0.shown_waiting.fetch_add(1, Ordering::Relaxed);
        Waiting(&self.0.shown_waiting)
    }

    fn shown_waits(&self) -> bool {
        self.0.shown_waiting.load(Ordering::Relaxed) > 0
    }
}

/// A turn at `gate` for the tile of `key`; `None` when the tile is not wanted when its turn
/// comes, or the gate is closed. A tile asked for ahead that gets a turn while one on screen
/// waits gives it back and queues again, behind them: the gate hands a freed turn to whoever
/// waits longest, so each such round moves it behind every load that waited then.
pub async fn turn(
    wanted: &Wanted,
    key: &ThumbKey,
    gate: &Arc<Semaphore>,
) -> Option<OwnedSemaphorePermit> {
    loop {
        let waiting = (wanted.rank(key)? == Rank::Shown).then(|| wanted.waiting());
        let turn = Arc::clone(gate).acquire_owned().await.ok()?;
        drop(waiting);
        match wanted.rank(key)? {
            Rank::Ahead if wanted.shown_waits() => drop(turn),
            Rank::Shown | Rank::Ahead => return Some(turn),
        }
    }
}

#[cfg(test)]
#[path = "wanted_tests.rs"]
mod tests;
