//! A staged restore at the start of a window (RC-130-24). The database is exchanged only while no
//! other window and no headless `rcommander mcp` has it open - on Unix they would go on writing
//! into the file that was replaced - so the instance and the database lock are held alone over
//! the whole exchange. While somebody is there the restore stays staged, and the window says what
//! to do. Every window takes its own share before it opens the database.

use std::{path::Path, time::Duration};

use rc_db::{BackupError, Db};
use rc_update::install::{DatabaseAlone, InstanceLock, RecoveryLock, SHARE_WAIT_SECS};

use crate::update_cli;

/// How long a start waits for the others to end before it leaves the restore for the next one:
/// the window a person just closed to restart rCommander is still on its way out.
const ALONE_WAIT: Duration = Duration::from_secs(3);

/// What became of a staged restore.
#[derive(Debug)]
pub(super) enum Restored {
    /// None was staged.
    Nothing,
    /// It is the database now.
    Applied,
    /// Another window or a headless server has the database open; it stays staged.
    Waiting,
    Failed(BackupError),
}

/// What a start knows before it opens the database.
struct Opening {
    restored: Restored,
    /// This window's share of the instance lock, for as long as it runs.
    share: Option<InstanceLock>,
    /// The database is being exchanged, or is out of its place: opening it would create an empty
    /// one or write into the wrong file.
    refused: bool,
}

/// Puts a staged restore in place where nobody else has the database open, and takes this
/// window's share of the instance lock. Whether the database must not be opened comes second.
pub(super) async fn at_start() -> (Restored, bool) {
    let Ok(database) = Db::default_path() else {
        return (Restored::Nothing, false);
    };
    let share_wait = Duration::from_secs(SHARE_WAIT_SECS);
    let own = update_cli::take_start_share();
    let opening = before_open(&database, own, ALONE_WAIT, share_wait).await;
    update_cli::keep_start_share(opening.share);
    (opening.restored, opening.refused)
}

/// [`at_start`] for the database at `database`; `own` is the share this process holds already.
async fn before_open(
    database: &Path,
    own: Option<InstanceLock>,
    alone_wait: Duration,
    share_wait: Duration,
) -> Opening {
    let mut opening = Opening {
        restored: Restored::Nothing,
        share: own,
        refused: false,
    };
    // A data folder that is not there yet is `Db::open`'s to make, for its user alone; the
    // window's share follows in `Engine::start_updates`.
    let Some(data) = database.parent().filter(|data| data.is_dir()) else {
        return opening;
    };
    // One start at a time. Until the turn ends no other start judges by the instance lock
    // whether an update's first start is still at work, so its share can be let go meanwhile.
    let mut turn = None;
    if rc_db::restore_pending(database) {
        match RecoveryLock::wait(data) {
            Ok(held) => turn = Some(held),
            Err(error) => opening.restored = not_put_in_place(error),
        }
        // The start this one waited for may have put it in place.
        if turn.is_some() && rc_db::restore_pending(database) {
            drop(opening.share.take());
            opening.restored = exchange(database, data, alone_wait).await;
        }
    }
    if opening.share.is_none() {
        match InstanceLock::share_within(data, share_wait) {
            Ok(Some(share)) => opening.share = Some(share),
            Ok(None) => opening.refused = true,
            Err(error) => tracing::warn!(%error, "the instance lock is not held"),
        }
    }
    drop(turn);
    opening.refused |= rc_db::restore_interrupted(database);
    opening
}

/// Exchanges the database under both locks.
async fn exchange(database: &Path, data: &Path, wait: Duration) -> Restored {
    let alone = match DatabaseAlone::acquire(data, wait) {
        Ok(Some(alone)) => alone,
        Ok(None) => return Restored::Waiting,
        Err(error) => return not_put_in_place(error),
    };
    let restored = match rc_db::apply_pending_restore(database).await {
        Ok(true) => Restored::Applied,
        Ok(false) => Restored::Nothing,
        Err(error) => Restored::Failed(error),
    };
    drop(alone);
    restored
}

/// Removes the old database a restore left behind when the program ended before its last step
/// (RC-130-69), now that `db` is open. Under a share of the instance lock, so never while another
/// start exchanges the database; without one it stays for a later start, and so it does after a
/// restore that failed in this one. The private database of a start that could not open its own
/// has no file beside it.
pub(super) fn remove_previous(db: &Db, restored: &Restored) {
    let Some(data) = db.path().and_then(Path::parent) else {
        return;
    };
    if matches!(restored, Restored::Failed(_)) {
        return;
    }
    let Ok(Some(share)) = InstanceLock::share(data) else {
        return;
    };
    if let Err(error) = db.remove_restore_previous() {
        // The kind alone: no path and no name in the log.
        tracing::warn!(kind = ?error.kind(), "the database kept by an earlier restore was not removed");
    }
    drop(share);
}

/// The locks cannot be taken at all: whether somebody has the database open is unknown, so the
/// restore stays staged.
fn not_put_in_place(error: anyhow::Error) -> Restored {
    Restored::Failed(BackupError::RestoreSwap {
        source: std::io::Error::other(error),
    })
}

#[cfg(test)]
#[path = "restore_tests.rs"]
mod tests;
