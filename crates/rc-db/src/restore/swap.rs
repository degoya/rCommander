//! The exchange of the database for a checked restore (RC-130-24). The old file is kept beside it
//! as `<database>.restore-previous` until the new one passed its last look, and put back when it
//! does not: a restore that fails never leaves the start without its database.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use super::{beside, held, is_file, rejected_restore_path, remove_quietly, remove_sidecars};
use crate::backup::BackupError;

/// Where the old database is kept during the exchange.
fn previous_path(database: &Path) -> PathBuf {
    beside(database, ".restore-previous")
}

/// Whether an exchange ended halfway: the database is out of its place and the old one is kept
/// beside it. Opening the database now would create an empty one;
/// [`super::apply_pending_restore`] puts the old one back.
#[must_use]
pub fn restore_interrupted(database: &Path) -> bool {
    is_file(&previous_path(database)) && is_missing(database)
}

fn is_missing(path: &Path) -> bool {
    fs::symlink_metadata(path).is_err_and(|error| error.kind() == io::ErrorKind::NotFound)
}

/// Puts the old database back when [`restore_interrupted`].
pub(super) fn undo_interrupted(database: &Path) -> io::Result<()> {
    if restore_interrupted(database) {
        fs::rename(previous_path(database), database)?;
    }
    Ok(())
}

/// Renames the staged file over the database and looks once more that the database's name is
/// the checked `file` with its `digest`. The database before it is in its place again after
/// every failure.
///
/// # Errors
///
/// [`BackupError::RestoreSwap`] when a file cannot be moved, [`BackupError::RestoreRejected`]
/// when another file took the staged name after its check; it is set aside.
pub(super) async fn swap_in(
    file: &mut tokio::fs::File,
    digest: blake3::Hash,
    staged: &Path,
    database: &Path,
) -> Result<(), BackupError> {
    let swap = |source| BackupError::RestoreSwap { source };
    let previous = previous_path(database);
    keep(database, &previous).map_err(swap)?;
    let renamed =
        remove_sidecars(database, &["-wal", "-shm"]).and_then(|()| fs::rename(staged, database));
    if let Err(error) = renamed {
        if is_missing(database) {
            fs::rename(&previous, database).map_err(swap)?;
        } else {
            remove_quietly(&previous);
        }
        return Err(swap(error));
    }
    // A file put under the staged name between the last look and the rename is never kept as
    // the database.
    let Err(error) = held::still(file, database, digest).await else {
        remove_quietly(&previous);
        return Ok(());
    };
    let set_aside = rejected_restore_path(database);
    let moved = fs::rename(database, &set_aside);
    fs::rename(&previous, database).map_err(swap)?;
    moved.map_err(swap)?;
    Err(BackupError::RestoreRejected {
        set_aside,
        reason: error.to_string(),
    })
}

/// Keeps the database under `previous` too, replacing what an earlier exchange left there. A
/// second name, so the database is never out of its place; where the file system has no hard
/// links (FAT) it is moved, and [`undo_interrupted`] covers the moment in between.
fn keep(database: &Path, previous: &Path) -> io::Result<()> {
    match fs::remove_file(previous) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    fs::hard_link(database, previous).or_else(|_| fs::rename(database, previous))
}

#[cfg(test)]
#[path = "swap_tests.rs"]
mod tests;
