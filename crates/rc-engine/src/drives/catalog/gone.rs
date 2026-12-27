//! Which of this machine's drives are gone (RC-130-93): unplugged, not merely silent.
//!
//! A read that fails says nothing: a disk that wakes up, a stick that stutters and a folder without
//! rights fail as well. Only two facts together count, and neither waits on the drive:
//!
//! 1. The system's list of drives does not have it any more, in at least two lists that lie the
//!    catalog's timeout apart (the drive bar asks every few seconds). A stick that drops off the bus
//!    for a moment is back by then. An empty list is a list that failed.
//! 2. Its root does not stand: there is no such folder, or on Unix it is only the folder the drive
//!    was mounted on. A list that lost a drive by mistake, and a mount that goes to sleep and comes
//!    back when it is touched, are told apart by this. No answer in time is no evidence.
//!
//! Network drives are never gone here, whatever the list says, and neither is a drive whose kind the
//! system never told. The list holds no servers, WSL distributions or portable devices.

use std::{
    collections::BTreeMap,
    io::ErrorKind,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use super::{DriveCatalog, lock};
use crate::drives::{DriveKind, RawDrive};
use crate::recover::LogPanic as _;

/// This machine's own drives as the lists had them last, by id; those missing now too.
#[derive(Default)]
pub(super) struct Seen(BTreeMap<String, Last>);

struct Last {
    drive: RawDrive,
    missing: Option<Missing>,
}

/// Since when a drive is on no list.
#[derive(Clone, Copy)]
struct Missing {
    first: Instant,
    latest: Instant,
}

impl Seen {
    /// A list of the system's, taken at `now`.
    pub(super) fn listed(&mut self, drives: &[RawDrive], now: Instant) {
        if drives.is_empty() {
            return;
        }
        for last in self.0.values_mut() {
            let first = last.missing.map_or(now, |missing| missing.first);
            last.missing = Some(Missing { first, latest: now });
        }
        for drive in drives {
            match drive.kind {
                DriveKind::Network => {
                    self.0.remove(&drive.id);
                }
                // A drive on its way out may not tell its kind any more: what it was counts.
                DriveKind::Unknown => {
                    if let Some(last) = self.0.get_mut(&drive.id) {
                        last.missing = None;
                    }
                }
                _ => {
                    let last = Last {
                        drive: drive.clone(),
                        missing: None,
                    };
                    self.0.insert(drive.id.clone(), last);
                }
            }
        }
    }

    /// The drive `id` when it is missing in lists at least `apart` from each other.
    fn missing_for(&self, id: &str, apart: Duration) -> Option<&RawDrive> {
        let last = self.0.get(id)?;
        let missing = last.missing?;
        (missing.latest > missing.first
            && missing.latest.saturating_duration_since(missing.first) >= apart)
            .then_some(&last.drive)
    }
}

impl DriveCatalog {
    /// The id and root of every drive the last list no longer had: what [`crate::drives::drive_key`]
    /// needs to name the drive of a folder on one.
    pub(crate) fn missing_roots(&self) -> Vec<(String, PathBuf)> {
        let known = lock(&self.known);
        let missing = known.seen.0.values().filter(|last| last.missing.is_some());
        missing
            .map(|last| (last.drive.id.clone(), last.drive.root.clone()))
            .collect()
    }

    /// Whether the last list had the local drive `id`.
    pub(crate) fn has_local(&self, id: &str) -> bool {
        self.kind_of(id)
            .is_some_and(|kind| kind != DriveKind::Network)
    }

    /// The label of the drive `id` when it is gone; `None` for one that is there, may be there, or
    /// is not this machine's own.
    pub(crate) async fn gone(&self, id: &str) -> Option<String> {
        let label = {
            let known = lock(&self.known);
            known
                .seen
                .missing_for(id, self.timeout)
                .map(|drive| drive.label.clone())
        }?;
        (self.stands(id).await == Some(false)).then_some(label)
    }

    /// Whether the root of the drive `id` stands; `None` for a drive no list had, for no answer in
    /// time, and while an earlier question is open: a root that hangs costs one thread.
    pub(crate) async fn stands(&self, id: &str) -> Option<bool> {
        let (root, listed) = {
            let mut known = lock(&self.known);
            let last = known.seen.0.get(id)?;
            let asked = (last.drive.root.clone(), last.missing.is_none());
            if !known.standing.insert(id.to_owned()) {
                return None;
            }
            asked
        };
        let known = std::sync::Arc::clone(&self.known);
        let id = id.to_owned();
        let asked = tokio::task::spawn_blocking(move || {
            let stands = root_stands(&root, listed);
            lock(&known).standing.remove(&id);
            stands
        });
        tokio::time::timeout(self.timeout, asked)
            .await
            .ok()?
            .log_panic("engine.drive_root")
            .ok()
    }
}

/// Whether `root` is there: any answer but "no such folder" counts as yes. A drive that is not
/// `listed` must also be mounted there.
fn root_stands(root: &Path, listed: bool) -> bool {
    match std::fs::metadata(root) {
        Ok(found) => listed || mounted(root, &found),
        Err(error) => error.kind() != ErrorKind::NotFound,
    }
}

/// Whether something is mounted on `root`, which `found` describes: it lies on another device than
/// the folder above it. An unmounted drive leaves its empty folder behind.
#[cfg(unix)]
fn mounted(root: &Path, found: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::MetadataExt as _;
    root.parent()
        .and_then(|above| std::fs::metadata(above).ok())
        .is_none_or(|above| above.dev() != found.dev())
}

/// A drive letter without a drive has no root at all.
#[cfg(not(unix))]
fn mounted(_root: &Path, _found: &std::fs::Metadata) -> bool {
    true
}

#[cfg(test)]
#[path = "gone_tests.rs"]
mod tests;
