use std::path::{Path, PathBuf};

use super::{previous_path, restore_interrupted, swap_in};
use crate::{
    BackupError, DB_FILE, Db, apply_pending_restore, rejected_restore_path, restore_pending,
    staged_restore_path,
};

/// A database in `dir` whose `state` is "current", with a backup of "backed up" staged.
async fn staged(dir: &Path) -> PathBuf {
    let path = dir.join(DB_FILE);
    let db = Db::open(&path).await.expect("open");
    db.set("state", "backed up").await.expect("set");
    let backup = dir.join("backup.db");
    db.backup_to(&backup, false).await.expect("backup");
    db.set("state", "current").await.expect("set");
    db.restore_from(&backup).await.expect("restore");
    db.close().await;
    path
}

async fn state_of(path: &Path) -> Option<String> {
    let db = Db::open(path).await.expect("open");
    let state = db.get::<String>("state").await.expect("get");
    db.close().await;
    state
}

/// RC-130-24: when the last look after the rename finds another file than the checked one, that
/// file is set aside and the old database is back in its place, not missing.
#[tokio::test]
async fn a_failed_last_look_puts_the_old_database_back() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = staged(dir.path()).await;
    let waiting = staged_restore_path(&path);
    let mut file = tokio::fs::File::open(&waiting).await.expect("open");
    let other = blake3::hash(b"what was checked");
    match swap_in(&mut file, other, &waiting, &path).await {
        Err(BackupError::RestoreRejected { set_aside, .. }) => {
            assert_eq!(set_aside, rejected_restore_path(&path));
        }
        result => panic!("expected restore_rejected, got {result:?}"),
    }
    drop(file);
    assert!(rejected_restore_path(&path).is_file());
    assert!(path.is_file(), "the database is in its place");
    assert!(!previous_path(&path).exists());
    assert_eq!(state_of(&path).await.as_deref(), Some("current"));
}

/// A database that cannot be exchanged stays as it is, the restore keeps waiting, and the next
/// start puts it in place. A folder under the kept file's name stands for the obstacle.
#[tokio::test]
async fn a_restore_that_cannot_be_put_in_place_is_tried_again() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = staged(dir.path()).await;
    let obstacle = previous_path(&path);
    std::fs::create_dir(&obstacle).expect("mkdir");

    let failed = apply_pending_restore(&path).await.expect_err("no swap");
    assert_eq!(failed.code(), "restore_swap_failed");
    assert!(restore_pending(&path), "it still waits");
    assert_eq!(state_of(&path).await.as_deref(), Some("current"));

    std::fs::remove_dir(&obstacle).expect("rmdir");
    assert!(apply_pending_restore(&path).await.expect("swap"));
    assert!(!restore_pending(&path));
    assert!(!previous_path(&path).exists());
    assert_eq!(state_of(&path).await.as_deref(), Some("backed up"));
}

/// The rename itself fails: the database stays, and nothing is left beside it.
#[tokio::test]
async fn a_failed_rename_leaves_the_database() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = staged(dir.path()).await;
    let waiting = staged_restore_path(&path);
    let mut file = tokio::fs::File::open(&waiting).await.expect("open");
    let digest = blake3::hash(b"never compared");
    let gone = dir.path().join("gone");
    let failed = swap_in(&mut file, digest, &gone, &path)
        .await
        .expect_err("no file to rename");
    assert_eq!(failed.code(), "restore_swap_failed");
    drop(file);
    assert!(!previous_path(&path).exists());
    assert_eq!(state_of(&path).await.as_deref(), Some("current"));
}

/// An exchange that ended between its two moves: the old database comes back first, then the
/// restore that still waits is put in place.
#[tokio::test]
async fn an_interrupted_exchange_is_undone_at_the_next_start() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = staged(dir.path()).await;
    let waiting = staged_restore_path(&path);
    let later = dir.path().join("later");
    std::fs::rename(&waiting, &later).expect("take away");
    std::fs::rename(&path, previous_path(&path)).expect("interrupt");
    assert!(restore_interrupted(&path));
    assert!(restore_pending(&path));
    assert!(!apply_pending_restore(&path).await.expect("undo"));
    assert!(!restore_interrupted(&path));
    assert_eq!(state_of(&path).await.as_deref(), Some("current"));

    std::fs::rename(&later, &waiting).expect("bring back");
    std::fs::rename(&path, previous_path(&path)).expect("interrupt");
    assert!(apply_pending_restore(&path).await.expect("swap"));
    assert_eq!(state_of(&path).await.as_deref(), Some("backed up"));
}
