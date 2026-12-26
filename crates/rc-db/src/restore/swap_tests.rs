use std::path::{Path, PathBuf};

use sqlx::{Connection as _, SqliteConnection, sqlite::SqliteConnectOptions};

use super::{beside, held, previous_path, restore_interrupted, swap_in};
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

/// [`staged`], and then a crash: the last change, "late", is only in the database's WAL.
async fn staged_with_a_wal(dir: &Path) -> PathBuf {
    let path = staged(dir).await;
    let wal = beside(&path, "-wal");
    let db = Db::open(&path).await.expect("open");
    db.set("state", "late").await.expect("set");
    let database = std::fs::read(&path).expect("read the database");
    let log = std::fs::read(&wal).expect("read the WAL");
    // The close takes the WAL in and removes it; the crash did not get that far.
    db.close().await;
    std::fs::write(&path, &database).expect("write the database");
    std::fs::write(&wal, &log).expect("write the WAL");

    let alone = dir.join("alone.db");
    std::fs::write(&alone, &database).expect("write a copy");
    assert_eq!(state_of(&alone).await.as_deref(), Some("current"));
    path
}

/// Whether SQLite would find a WAL or its index beside the database at `path`.
fn has_sidecars(path: &Path) -> bool {
    beside(path, "-wal").exists() || beside(path, "-shm").exists()
}

/// RC-130-68: the restored file is rejected after the rename, and the old database comes back with
/// the change only its WAL held.
#[tokio::test]
async fn a_rejected_restore_keeps_what_only_the_wal_held() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = staged_with_a_wal(dir.path()).await;
    let waiting = staged_restore_path(&path);
    let mut file = tokio::fs::File::open(&waiting).await.expect("open");
    let other = blake3::hash(b"what was checked");
    let failed = swap_in(&mut file, other, &waiting, &path)
        .await
        .expect_err("rejected");
    assert_eq!(failed.code(), "restore_rejected");
    drop(file);
    assert!(rejected_restore_path(&path).is_file());
    assert!(!previous_path(&path).exists());
    assert_eq!(state_of(&path).await.as_deref(), Some("late"));
}

/// RC-130-68: the same where the rename itself fails.
#[tokio::test]
async fn a_failed_rename_keeps_what_only_the_wal_held() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = staged_with_a_wal(dir.path()).await;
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
    assert_eq!(state_of(&path).await.as_deref(), Some("late"));
}

/// RC-130-68: the program ends right after the rename. The kept database is whole by itself, and
/// it is what comes back when the restored file is not in its place.
///
/// The exchange must not reach its end: the last look at the file, the one step after the rename,
/// runs on the runtime's blocking threads, and the only one is held until the exchange was dropped.
#[test]
fn an_exchange_cut_off_keeps_what_only_the_wal_held() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .max_blocking_threads(1)
        .build()
        .expect("runtime");
    runtime.block_on(async {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = staged_with_a_wal(dir.path()).await;
        let waiting = staged_restore_path(&path);
        let mut file = tokio::fs::File::open(&waiting).await.expect("open");
        let digest = held::digest(&mut file).await.expect("digest");
        let renamed = async {
            while waiting.exists() {
                tokio::task::yield_now().await;
            }
        };
        let (release, held) = std::sync::mpsc::channel::<()>();
        let holding = tokio::task::spawn_blocking(move || held.recv());
        tokio::select! {
            biased;
            result = swap_in(&mut file, digest, &waiting, &path) => {
                panic!("the exchange was not cut off: {result:?}")
            }
            () = renamed => {}
        }
        release.send(()).expect("the thread waits");
        holding.await.expect("joined").expect("released");
        drop(file);
        assert!(previous_path(&path).is_file());
        assert!(!has_sidecars(&path), "nothing to replay into the new file");

        // Between the two moves of a file system without hard links there is only the kept file.
        std::fs::rename(&path, dir.path().join("later")).expect("take away");
        assert!(restore_interrupted(&path));
        assert!(!apply_pending_restore(&path).await.expect("undo"));
        assert_eq!(state_of(&path).await.as_deref(), Some("late"));
    });
}

/// RC-130-68: while another connection keeps the WAL from being taken in, nothing is exchanged and
/// no file goes; the next start puts the restore in place.
#[tokio::test]
async fn a_wal_that_cannot_be_taken_in_stops_the_exchange() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = staged_with_a_wal(dir.path()).await;
    let options = SqliteConnectOptions::new().filename(&path);
    let mut reader = SqliteConnection::connect_with(&options)
        .await
        .expect("connect");
    sqlx::raw_sql("BEGIN; SELECT COUNT(*) FROM settings")
        .execute(&mut reader)
        .await
        .expect("read");

    let failed = apply_pending_restore(&path).await.expect_err("no swap");
    assert_eq!(failed.code(), "restore_swap_failed");
    assert!(restore_pending(&path), "it still waits");
    assert!(!previous_path(&path).exists());
    assert!(beside(&path, "-wal").exists(), "the WAL stays");
    reader.close().await.expect("close");
    assert_eq!(state_of(&path).await.as_deref(), Some("late"));

    assert!(apply_pending_restore(&path).await.expect("swap"));
    assert_eq!(state_of(&path).await.as_deref(), Some("backed up"));
}

/// RC-130-68: after a restore none of the old database's files is left, and nothing of its WAL is
/// in the restored one.
#[tokio::test]
async fn a_restore_leaves_no_file_of_the_old_database() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = staged_with_a_wal(dir.path()).await;
    let waiting = staged_restore_path(&path);
    let mut file = tokio::fs::File::open(&waiting).await.expect("open");
    let digest = held::digest(&mut file).await.expect("digest");
    swap_in(&mut file, digest, &waiting, &path)
        .await
        .expect("swap");
    drop(file);
    assert!(!has_sidecars(&path));
    assert!(!previous_path(&path).exists());
    assert_eq!(state_of(&path).await.as_deref(), Some("backed up"));
}

/// RC-130-69: what an exchange left behind goes once the database is open, and only that file.
#[tokio::test]
async fn an_open_database_lets_the_kept_one_go() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join(DB_FILE);
    let kept = previous_path(&path);
    let db = Db::open(&path).await.expect("open");
    assert!(!db.remove_restore_previous().expect("nothing there"));
    std::fs::write(&kept, "the old database").expect("write");
    assert!(db.remove_restore_previous().expect("removed"));
    assert!(!kept.exists());
    assert!(path.is_file());
    db.close().await;
}

/// RC-130-69: a folder under the kept file's name is nobody's leftover.
#[tokio::test]
async fn a_folder_under_the_kept_name_stays() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join(DB_FILE);
    let kept = previous_path(&path);
    std::fs::create_dir(&kept).expect("mkdir");
    let db = Db::open(&path).await.expect("open");
    assert!(!db.remove_restore_previous().expect("left alone"));
    assert!(kept.is_dir());
    db.close().await;
}

/// RC-130-69: neither is a link, and what it leads to stays too.
#[cfg(unix)]
#[tokio::test]
async fn a_link_under_the_kept_name_stays() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join(DB_FILE);
    let kept = previous_path(&path);
    let target = dir.path().join("target");
    std::fs::write(&target, "elsewhere").expect("write");
    std::os::unix::fs::symlink(&target, &kept).expect("link");
    let db = Db::open(&path).await.expect("open");
    assert!(!db.remove_restore_previous().expect("left alone"));
    assert!(std::fs::symlink_metadata(&kept).is_ok_and(|meta| meta.is_symlink()));
    assert!(target.is_file());
    db.close().await;
}

/// RC-130-69: with no database in its place the kept one is the only one. Unix only: Windows does
/// not rename an open database.
#[cfg(unix)]
#[tokio::test]
async fn the_kept_database_stays_while_the_database_is_missing() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join(DB_FILE);
    let kept = previous_path(&path);
    let db = Db::open(&path).await.expect("open");
    std::fs::rename(&path, &kept).expect("interrupt");
    assert!(!db.remove_restore_previous().expect("left alone"));
    assert!(restore_interrupted(&path));
    db.close().await;
}
