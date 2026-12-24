use std::{io, time::Duration};

use super::{ArchiveTurns, in_use};

/// Access denied is "open elsewhere" on Windows only (RC-110-26): on Linux it is a folder that
/// may not be written to, reported as such at once instead of after five tries.
#[test]
fn access_denied_means_in_use_on_windows_only() {
    let denied = io::Error::from(io::ErrorKind::PermissionDenied);
    assert_eq!(in_use(&denied), cfg!(windows));
    // `ERROR_SHARING_VIOLATION` is Windows' number; elsewhere 32 is a broken pipe.
    assert_eq!(in_use(&io::Error::from_raw_os_error(32)), cfg!(windows));
    assert!(!in_use(&io::Error::from(io::ErrorKind::NotFound)));
}

/// One archive is held by one job at a time, another one is not waited for.
#[tokio::test]
async fn an_archive_is_held_by_one_at_a_time() {
    let dir = tempfile::tempdir().expect("tempdir");
    let archive = dir.path().join("a.zip");
    std::fs::write(&archive, b"zip").expect("write");
    let turns = ArchiveTurns::default();
    let held = turns.take(&archive).await;
    let other = dir.path().join("b.zip");
    drop(turns.take(&other).await);
    // The same file over another way.
    let around = dir.path().join(".").join("a.zip");
    let soon = Duration::from_millis(50);
    let waited = tokio::time::timeout(soon, turns.take(&around)).await;
    assert!(waited.is_err(), "still held");
    drop(held);
    drop(turns.take(&around).await);
}
