use std::path::PathBuf;

use rc_db::DB_FILE;
use rc_update::install::DatabaseLock;

use super::*;

const NOW: Duration = Duration::ZERO;
/// Longer than anything here takes; only a failure waits it out.
const LONG: Duration = Duration::from_secs(30);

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

/// The restore waits while `share` is held and is put in place once it is let go.
async fn waits_for(share: impl Sized, path: &Path) {
    let opening = before_open(path, None, NOW, NOW).await;
    assert!(
        matches!(opening.restored, Restored::Waiting),
        "{:?}",
        opening.restored
    );
    assert!(!opening.refused, "the window opens the database as it is");
    assert!(opening.share.is_some(), "under its own share");
    assert!(rc_db::restore_pending(path), "it stays staged");
    assert_eq!(state_of(path).await.as_deref(), Some("current"));
    drop(opening);
    drop(share);

    let opening = before_open(path, None, NOW, NOW).await;
    assert!(
        matches!(opening.restored, Restored::Applied),
        "{:?}",
        opening.restored
    );
    assert!(opening.share.is_some());
    assert_eq!(state_of(path).await.as_deref(), Some("backed up"));
}

/// RC-130-24: the database is not exchanged under another window.
#[tokio::test]
async fn a_restore_waits_until_the_other_window_is_closed() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = staged(dir.path()).await;
    let window = InstanceLock::share(dir.path()).expect("lock");
    assert!(window.is_some());
    waits_for(window, &path).await;
}

/// RC-130-24: nor under a headless `rcommander mcp`.
#[tokio::test]
async fn a_restore_waits_until_the_headless_server_has_ended() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = staged(dir.path()).await;
    let server = DatabaseLock::share(dir.path()).expect("lock");
    assert!(server.is_some());
    waits_for(server, &path).await;
}

/// The share a start took to prove an update does not keep its own restore waiting, and it has
/// one again afterwards.
#[tokio::test]
async fn a_starts_own_share_does_not_hold_up_its_restore() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = staged(dir.path()).await;
    let own = InstanceLock::share(dir.path()).expect("lock");
    assert!(own.is_some());
    let opening = before_open(&path, own, NOW, NOW).await;
    assert!(
        matches!(opening.restored, Restored::Applied),
        "{:?}",
        opening.restored
    );
    assert!(opening.share.is_some());
    assert!(!InstanceLock::wait_until_free(dir.path(), NOW).expect("lock"));
}

/// RC-130-24: a window does not open the database while another start exchanges it.
#[tokio::test]
async fn a_window_waits_while_the_database_is_exchanged() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join(DB_FILE);
    let exchange = DatabaseAlone::acquire(dir.path(), NOW)
        .expect("lock")
        .expect("free");
    let opening = before_open(&path, None, NOW, NOW).await;
    assert!(opening.refused);
    assert!(opening.share.is_none());

    let holder = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(300));
        drop(exchange);
    });
    let opening = before_open(&path, None, NOW, LONG).await;
    assert!(!opening.refused);
    assert!(opening.share.is_some());
    holder.join().expect("holder");
}

/// The first start of all leaves the data folder to `Db::open`, which makes it for its user
/// alone.
#[tokio::test]
async fn a_start_without_a_data_folder_makes_none() {
    let root = tempfile::tempdir().expect("tempdir");
    let data = root.path().join("data");
    let opening = before_open(&data.join(DB_FILE), None, NOW, NOW).await;
    assert!(!opening.refused);
    assert!(!data.exists());
}
