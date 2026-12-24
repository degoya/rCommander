//! The exchange of the database for a checked restore (RC-130-24). The old file is kept beside it
//! as `<database>.restore-previous` until the new one passed its last look, and put back when it
//! does not: a restore that fails never leaves the start without its database. Before any of that
//! the old file takes in what only its WAL held, so it is whole without its `-wal` and `-shm`
//! wherever the exchange ends (RC-130-68).

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use sqlx::{Connection as _, SqliteConnection, sqlite::SqliteConnectOptions};

use super::{beside, held, is_file, rejected_restore_path, remove_quietly, remove_sidecars};
use crate::{Db, backup::BackupError};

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

impl Db {
    /// Removes the old database an exchange left under `<database>.restore-previous` when the
    /// program ended before its last step (RC-130-69); whether there was one. This database is
    /// open and migrated, so that copy is no longer needed. Without a database in its place it is
    /// the only one and stays ([`restore_interrupted`]), and so does a folder or a link of that name.
    ///
    /// The caller holds a share of the locks an exchange takes alone: until its end the copy is
    /// what a failed exchange puts back.
    ///
    /// # Errors
    ///
    /// The file cannot be removed.
    pub fn remove_restore_previous(&self) -> io::Result<bool> {
        let Some(database) = self.path() else {
            return Ok(false);
        };
        let previous = previous_path(database);
        if is_missing(database) || !is_file(&previous) {
            return Ok(false);
        }
        match fs::remove_file(&previous) {
            Ok(()) => Ok(true),
            // Another window's start was faster.
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
            Err(error) => Err(error),
        }
    }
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
/// every failure, with every change its WAL held.
///
/// # Errors
///
/// [`BackupError::RestoreSwap`] when the old WAL cannot be taken in - then nothing was touched -
/// or a file cannot be moved, [`BackupError::RestoreRejected`]
/// when another file took the staged name after its check; it is set aside.
pub(super) async fn swap_in(
    file: &mut tokio::fs::File,
    digest: blake3::Hash,
    staged: &Path,
    database: &Path,
) -> Result<(), BackupError> {
    let swap = |source| BackupError::RestoreSwap { source };
    let previous = previous_path(database);
    // While the database is in its place: from here on it needs no file beside it, and none is
    // left that SQLite could replay into the restored one.
    settle(database).await.map_err(swap)?;
    remove_sidecars(database, &["-wal", "-shm"]).map_err(swap)?;
    keep(database, &previous).map_err(swap)?;
    if let Err(error) = fs::rename(staged, database) {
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

/// Writes what only the WAL of the database holds into its file, and fails unless all of it is
/// there. Closing the last connection does the same, but SQLite reports no failure of it (a full
/// disk, another connection): the WAL then stays, and it is the only sign.
async fn settle(database: &Path) -> io::Result<()> {
    let options = SqliteConnectOptions::new().filename(database);
    let mut connection = SqliteConnection::connect_with(&options)
        .await
        .map_err(io::Error::other)?;
    let written = sqlx::query("PRAGMA wal_checkpoint")
        .execute(&mut connection)
        .await;
    // What a failed close leaves behind is looked at below.
    let _ = connection.close().await;
    written.map_err(io::Error::other)?;
    match fs::symlink_metadata(beside(database, "-wal")) {
        Ok(wal) if wal.len() > 0 => Err(io::Error::other(
            "the write-ahead log of the current database could not be taken in",
        )),
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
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
