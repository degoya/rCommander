//! A tree whose plugin knows the version of a file (contract 0.10.0, RC-130-13): a file replaced by
//! one of the same size and time is told apart in every step.

use std::{path::Path, sync::atomic::Ordering};

use rc_vfs::{FileVersion, FileVersions as _, Vfs, VfsError};
use tokio::io::{AsyncReadExt as _, AsyncSeekExt as _, AsyncWriteExt as _};

use super::super::test_support::{FULL, FakeTree, backend};

const SIZE: usize = 3_000_000;

fn a() -> &'static Path {
    Path::new("/a")
}

/// A tree that knows versions, with `/a` of [`SIZE`] ones.
fn versioned() -> std::sync::Arc<FakeTree> {
    let fake = FakeTree::new();
    fake.versions.store(true, Ordering::SeqCst);
    fake.file("/a", &vec![1; SIZE]);
    fake
}

fn count(fake: &FakeTree, call: &str) -> usize {
    let calls = fake.calls();
    let named = |line: &&String| line.split(' ').next() == Some(call);
    calls.iter().filter(named).count()
}

async fn read_all(vfs: &dyn Vfs) -> std::io::Result<Vec<u8>> {
    let mut stream = vfs.open_read(a()).await.map_err(VfsError::into_io)?;
    let mut bytes = Vec::new();
    stream.read_to_end(&mut bytes).await.map(|_| bytes)
}

fn assert_changed<T>(result: Result<T, VfsError>) {
    let error = result.err().expect("another version");
    assert!(error.is_file_changed(), "{error}");
    assert!(matches!(error, VfsError::Plugin { said: None, .. }));
}

#[tokio::test]
async fn a_file_is_asked_for_its_version_once_and_never_looked_at_again() {
    let fake = versioned();
    let vfs = backend(&fake, FULL, 2);
    assert!(read_all(&vfs).await.expect("read") == vec![1; SIZE]);
    assert_eq!(count(&fake, "stat_version"), 1);
    assert_eq!(count(&fake, "stat"), 0, "no look per window");
    assert_eq!(count(&fake, "read"), 0, "every window is of the version");
    let last = fake.calls().pop().expect("calls");
    assert_eq!(last, format!("read_version /a {SIZE}+1"), "nothing behind");
}

/// Same size, same time, whichever window it falls into; the first one's too.
#[tokio::test]
async fn a_file_replaced_between_two_windows_ends_the_reading() {
    for window in [
        "read_version /a 0+",
        "read_version /a 262144+",
        "read_version /a 786432+",
    ] {
        let fake = versioned();
        fake.meanwhile(window, "/a", &vec![2; SIZE]);
        let failed = read_all(&backend(&fake, FULL, 2)).await;
        let failed = failed.expect_err("replaced");
        assert_changed::<()>(Err(VfsError::from_io(failed, a())));
    }
}

/// Replaced twice between the look and the read, back to the first contents: another version, though
/// a look before and after would see the same.
#[tokio::test]
async fn a_file_replaced_and_put_back_is_another_version() {
    let fake = versioned();
    let vfs = backend(&fake, FULL, 1);
    let version = vfs.version(a()).await.expect("asked").expect("known");
    fake.meanwhile("read_version", "/a", &vec![2; SIZE]);
    fake.meanwhile("read_version", "/a", &vec![1; SIZE]);
    assert_changed(vfs.open_read_version(a(), 0, Some(&version)).await);
}

/// A plugin that ends a window early is asked for a byte more: there is one, so it was no end.
#[tokio::test]
async fn a_window_cut_short_is_not_the_end_of_the_version() {
    let fake = versioned();
    fake.cut_short.store(true, Ordering::SeqCst);
    let failed = read_all(&backend(&fake, FULL, 1)).await;
    let failed = failed.expect_err("a hole");
    assert_eq!(VfsError::from_io(failed, a()).code(), "plugin_bad_output");
}

#[tokio::test]
async fn the_end_of_a_seekable_file_is_its_versions() {
    let fake = versioned();
    let vfs = backend(&fake, FULL, 2);
    let mut stream = vfs.open_read_seekable(a()).await.expect("open");
    let end = stream.seek(std::io::SeekFrom::End(-2)).await.expect("seek");
    assert_eq!(end, SIZE as u64 - 2);
    let mut tail = Vec::new();
    stream.read_to_end(&mut tail).await.expect("read");
    assert_eq!(tail, [1, 1]);
    assert_eq!(count(&fake, "read"), 0);

    // Replaced after the look at its size by a longer one, by a shorter one.
    for size in [SIZE + 1, SIZE - 1] {
        let fake = versioned();
        fake.meanwhile("stat_version", "/a", &vec![2; size]);
        assert_changed(backend(&fake, FULL, 2).open_read_seekable(a()).await);
    }
    // While it is open, whatever is sought next.
    let mut stream = vfs.open_read_seekable(a()).await.expect("open");
    fake.file("/a", &vec![2; SIZE]);
    stream
        .seek(std::io::SeekFrom::Start(2_000_000))
        .await
        .expect("seek");
    let failed = stream.read_exact(&mut [0; 4]).await.expect_err("replaced");
    assert_changed::<()>(Err(VfsError::from_io(failed, a())));

    let empty = FakeTree::new();
    empty.versions.store(true, Ordering::SeqCst);
    empty.file("/a", b"");
    let mut stream = backend(&empty, FULL, 1)
        .open_read_seekable(a())
        .await
        .expect("an empty file");
    assert_eq!(stream.read_to_end(&mut Vec::new()).await.expect("read"), 0);
}

/// Each step is the version's or nothing.
#[tokio::test]
async fn another_version_is_neither_removed_nor_replaced() {
    let fake = versioned();
    fake.file("/part", b"new");
    let vfs = backend(&fake, FULL, 1);
    let old = vfs.version(a()).await.expect("asked").expect("known");
    fake.file("/a", &vec![2; SIZE]);

    assert_changed(vfs.remove_version(a(), &old).await);
    assert_changed(vfs.rename_onto_version(Path::new("/part"), a(), &old).await);
    for size in [Some(3), None] {
        let mut out = vfs.open_write_version(a(), &old, size).await.expect("open");
        let written = match out.write_all(b"new").await {
            Ok(()) => out.shutdown().await,
            Err(error) => Err(error),
        };
        let failed = written.expect_err("another version");
        assert_changed::<()>(Err(VfsError::from_io(failed, a())));
    }
    assert!(fake.bytes("/a") == Some(vec![2; SIZE]));
    assert!(fake.has("/part"));

    let now = vfs.version(a()).await.expect("asked").expect("known");
    vfs.rename_onto_version(Path::new("/part"), a(), &now)
        .await
        .expect("replaced");
    assert_eq!(fake.bytes("/a").as_deref(), Some(&b"new"[..]));
    let now = vfs.version(a()).await.expect("asked").expect("known");
    vfs.remove_version(a(), &now).await.expect("removed");
    assert!(!fake.has("/a"));
    let gone = vfs.remove_version(a(), &now).await.expect_err("gone");
    assert!(matches!(gone, VfsError::NotFound { .. }), "{gone}");
}

/// The plugin of an earlier contract, or one that does not know: today's comparison.
#[tokio::test]
async fn a_file_without_a_version_is_told_by_size_and_time() {
    let fake = FakeTree::new();
    fake.file("/a", &vec![1; SIZE]);
    let vfs = backend(&fake, FULL, 1);
    assert_eq!(vfs.version(a()).await.expect("asked"), None::<FileVersion>);
    assert!(read_all(&vfs).await.expect("read") == vec![1; SIZE]);
    assert!(count(&fake, "stat") > 1, "a look per window");
    assert_eq!(count(&fake, "read_version"), 0);
    fake.meanwhile("read /a 524288+", "/a", &vec![2; SIZE]);
    let failed = read_all(&vfs).await.expect_err("another time");
    assert_changed::<()>(Err(VfsError::from_io(failed, a())));
}

/// A plugin that knows versions but not this file's, as a server with weak `ETag`s only: it is asked
/// once, by the job or by the reading, whatever is read and sought after that.
#[tokio::test]
async fn a_file_without_a_version_is_asked_for_it_once() {
    let fake = versioned();
    fake.weak.store(true, Ordering::SeqCst);
    let vfs = backend(&fake, FULL, 2);
    assert!(read_all(&vfs).await.expect("read") == vec![1; SIZE]);
    assert_eq!(count(&fake, "stat_version"), 1, "not once a window");

    assert_eq!(vfs.version(a()).await.expect("asked"), None);
    for offset in [0, 5] {
        let mut stream = vfs
            .open_read_version(a(), offset, None)
            .await
            .expect("open");
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.expect("read");
        assert_eq!(bytes.len() as u64, SIZE as u64 - offset);
    }
    assert_eq!(
        count(&fake, "stat_version"),
        2,
        "only for the second reading"
    );
    assert_eq!(count(&fake, "read_version"), 0);

    // A small one, which ends in its first window.
    fake.file("/small", b"abc");
    let mut stream = vfs
        .open_read_seekable(Path::new("/small"))
        .await
        .expect("open");
    let mut bytes = Vec::new();
    stream.read_to_end(&mut bytes).await.expect("read");
    stream
        .seek(std::io::SeekFrom::Start(1))
        .await
        .expect("seek");
    stream.read_to_end(&mut bytes).await.expect("read");
    assert_eq!(bytes, b"abcbc");
    assert_eq!(count(&fake, "stat_version"), 3);
}

/// The code means that only for a call of one version: a plugin that answers it elsewhere has failed
/// in a way nothing is known of, and its words are not rCommander's.
#[tokio::test]
async fn the_contracts_code_means_nothing_elsewhere() {
    let fake = versioned();
    let vfs = backend(&fake, FULL, 1);
    fake.fail(rc_plugin_api::filesystem::version_changed());
    let failed = Vfs::stat(&vfs, a()).await.expect_err("refused");
    assert_eq!(failed.code(), "plugin_failed");
}
