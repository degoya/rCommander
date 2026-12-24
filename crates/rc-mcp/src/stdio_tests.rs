use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use rc_db::DB_FILE;
use rc_update::install::{DatabaseAlone, InstanceLock};

use super::open_shared;

fn alone(data: &std::path::Path) -> Option<DatabaseAlone> {
    DatabaseAlone::acquire(data, Duration::ZERO).expect("lock")
}

/// RC-130-24: a headless server opens the database only once a restore let go of it, and holds
/// its share from then on.
#[tokio::test]
async fn a_server_waits_while_the_database_is_exchanged() {
    let data = tempfile::tempdir().expect("tempdir");
    let path = data.path().join(DB_FILE);
    let exchange = alone(data.path()).expect("free");
    assert!(open_shared(&path, Duration::ZERO).await.is_err());
    assert!(!path.exists(), "nothing was opened during the exchange");

    let done = Arc::new(AtomicBool::new(false));
    let finished = Arc::clone(&done);
    let holder = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(500));
        finished.store(true, Ordering::SeqCst);
        drop(exchange);
    });
    let (db, share) = open_shared(&path, Duration::from_secs(30))
        .await
        .expect("open");
    assert!(done.load(Ordering::SeqCst), "opened after the exchange");
    holder.join().expect("holder");
    assert!(share.is_some());
    assert!(alone(data.path()).is_none(), "the server holds its share");
    // The windows' lock stays free: a server never holds up an update.
    assert!(InstanceLock::wait_until_free(data.path(), Duration::ZERO).expect("lock"));
    db.close().await;
    drop(share);
    assert!(alone(data.path()).is_some());
}

/// The first start of all: the data folder is made with the database, the share follows.
#[tokio::test]
async fn a_server_without_a_data_folder_makes_it_and_holds_its_share() {
    let root = tempfile::tempdir().expect("tempdir");
    let data = root.path().join("data");
    let (db, share) = open_shared(&data.join(DB_FILE), Duration::ZERO)
        .await
        .expect("open");
    assert!(share.is_some());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = std::fs::metadata(&data).expect("meta").permissions().mode();
        assert_eq!(mode & 0o777, 0o700);
    }
    db.close().await;
}
