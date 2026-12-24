//! The new archive takes the old one's place: one job at a time per archive file ([`ArchiveTurns`],
//! RC-130-28), and only while the old archive is what the update began with, which is looked at
//! again before every try.

use std::{
    collections::HashMap,
    io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, Weak},
    time::Duration,
};

use rc_vfs::{ArchiveStamp, VfsPath, long_path};
use tokio::sync::OwnedMutexGuard;

use crate::{OpsError, recover::LockOrRecover as _, runner::Runner};

/// How often the new archive is tried onto the old one while the old one is still open: a reading
/// session that was let go closes its file a moment later.
const REPLACE_TRIES: u32 = 5;
const REPLACE_PAUSE: Duration = Duration::from_millis(100);

type Turn = tokio::sync::Mutex<()>;

/// The archive files the queue's jobs are at work on. An update holds its archive from the first
/// look to the replacement, a pack only while its archive takes its name; the next job waits.
#[derive(Clone, Default)]
pub(crate) struct ArchiveTurns(Arc<Mutex<HashMap<PathBuf, Weak<Turn>>>>);

impl ArchiveTurns {
    /// Waits until no other job holds the archive at `path`, whatever way leads there; it is held
    /// until the guard is dropped.
    pub(crate) async fn take(&self, path: &Path) -> OwnedMutexGuard<()> {
        let place = long_path(path);
        let place = tokio::fs::canonicalize(&place).await.unwrap_or(place);
        let turn = {
            let mut turns = self.0.lock_or_recover("update.turns");
            turns.retain(|_, turn| turn.strong_count() > 0);
            let turn = turns
                .get(&place)
                .and_then(Weak::upgrade)
                .unwrap_or_default();
            turns.insert(place, Arc::downgrade(&turn));
            turn
        };
        turn.lock_owned().await
    }
}

impl Runner {
    /// Puts the complete new archive `temp` in the place of `old`, which must still be as `stamp`
    /// says.
    pub(super) async fn take_place(
        &self,
        archive: &VfsPath,
        stamp: ArchiveStamp,
        temp: &Path,
        old: &Path,
    ) -> Result<(), OpsError> {
        self.unchanged(archive, stamp).await?;
        keep_rights(old, temp)
            .await
            .map_err(|error| OpsError::from_io(error, &archive.path))?;
        self.replace(archive, stamp, temp, old).await
    }

    /// Another job or program changed the archive: the new one is thrown away.
    async fn unchanged(&self, archive: &VfsPath, stamp: ArchiveStamp) -> Result<(), OpsError> {
        match self.stamp(archive).await {
            Ok(now) if now == stamp => Ok(()),
            _ => Err(OpsError::ArchiveChanged {
                path: archive.path.clone(),
            }),
        }
    }

    /// Lets go of the archive and renames `temp` onto it (`old`, its long form); a file still
    /// open elsewhere after a few tries is `archive_in_use`. Whoever had it open may have written
    /// it, so its state is compared before each of them.
    async fn replace(
        &self,
        archive: &VfsPath,
        stamp: ArchiveStamp,
        temp: &Path,
        old: &Path,
    ) -> Result<(), OpsError> {
        if let Some(hook) = &self.archive_release {
            hook.release(archive);
        }
        let mut tries = 0;
        loop {
            self.unchanged(archive, stamp).await?;
            match tokio::fs::rename(temp, old).await {
                Ok(()) => return Ok(()),
                Err(error) if in_use(&error) => {
                    tries += 1;
                    if tries >= REPLACE_TRIES {
                        return Err(OpsError::ArchiveInUse {
                            path: archive.path.clone(),
                        });
                    }
                    tokio::time::sleep(REPLACE_PAUSE).await;
                }
                Err(error) => return Err(OpsError::from_io(error, &archive.path)),
            }
        }
    }
}

/// Where the archive `path` lies: a link's target, else `path` itself.
pub(super) async fn real_place(path: PathBuf) -> PathBuf {
    match tokio::fs::symlink_metadata(&path).await {
        Ok(found) if found.file_type().is_symlink() => {
            tokio::fs::canonicalize(&path).await.unwrap_or(path)
        }
        _ => path,
    }
}

/// Gives the new archive `temp`, written as its owner's alone, the rights of `old` (Unix;
/// RC-120-95).
#[cfg(unix)]
async fn keep_rights(old: &Path, temp: &Path) -> io::Result<()> {
    let rights = tokio::fs::metadata(old).await?.permissions();
    tokio::fs::set_permissions(temp, rights).await
}

/// Windows gives a new file the rights of its folder.
#[cfg(not(unix))]
async fn keep_rights(_old: &Path, _temp: &Path) -> io::Result<()> {
    Ok(())
}

/// Whether renaming onto a file failed because it is open elsewhere: Windows' sharing violation
/// or access denied. Anywhere else an open file is no obstacle to a rename, and access denied
/// means what it says (a folder that may not be written to).
fn in_use(error: &io::Error) -> bool {
    /// `ERROR_SHARING_VIOLATION`, `ERROR_LOCK_VIOLATION`.
    const SHARING: [i32; 2] = [32, 33];
    cfg!(windows)
        && (error.kind() == io::ErrorKind::PermissionDenied
            || error
                .raw_os_error()
                .is_some_and(|code| SHARING.contains(&code)))
}

#[cfg(test)]
#[path = "place_tests.rs"]
mod tests;
