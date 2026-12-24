use std::{
    path::Path,
    sync::atomic::Ordering,
    time::{Duration, UNIX_EPOCH},
};

use rc_plugin_api::filesystem::{EntryKind as PluginKind, Listing};
use rc_plugin_types::{Failure, FailureKind};
use rc_vfs::{EntryKind, PropertyChange, TreeFeatures, Vfs, WriteMode};
use tokio::io::{AsyncReadExt as _, AsyncSeekExt as _, AsyncWriteExt as _};

use super::super::{
    read::MAX_WINDOW,
    test_support::{FULL, FakeTree, backend, entry},
};

fn long() -> Vec<u8> {
    (0..3_000_000_u32).map(|n| (n % 251) as u8).collect()
}

/// How many calls named `name` the tree got.
fn count(fake: &FakeTree, name: &str) -> usize {
    let calls = fake.calls();
    calls.iter().filter(|call| call.starts_with(name)).count()
}

#[tokio::test]
async fn a_file_is_read_in_windows_from_any_place() {
    let fake = FakeTree::new();
    let bytes = long();
    fake.file("/a", &bytes);
    let vfs = backend(&fake, FULL, 2);
    let path = Path::new("/a");

    let mut read = Vec::new();
    let mut stream = vfs.open_read(path).await.expect("open");
    stream.read_to_end(&mut read).await.expect("read");
    assert!(read == bytes);
    assert!(count(&fake, "read") > 2, "more than one window");

    let mut rest = Vec::new();
    let mut stream = vfs.open_read_at(path, 2_999_990).await.expect("open");
    stream.read_to_end(&mut rest).await.expect("read");
    assert!(rest == bytes[2_999_990..]);

    let mut stream = vfs.open_read_seekable(path).await.expect("open");
    let end = stream.seek(std::io::SeekFrom::End(-4)).await.expect("seek");
    assert_eq!(end, 2_999_996);
    let mut tail = Vec::new();
    stream.read_to_end(&mut tail).await.expect("read");
    assert!(tail == bytes[2_999_996..]);
    stream
        .seek(std::io::SeekFrom::Start(1))
        .await
        .expect("seek");
    let mut two = [0; 2];
    stream.read_exact(&mut two).await.expect("read");
    assert_eq!(two, [1, 2]);

    for call in fake.calls() {
        if let Some((_, length)) = call.split_once('+') {
            assert!(length.parse::<u64>().expect("a length") <= MAX_WINDOW);
        }
    }
    let missing = vfs.open_read(Path::new("/none")).await.map(drop);
    assert_eq!(missing.expect_err("nothing there").code(), "not_found");
}

/// One reading is one version of the file, whichever stores its windows come from.
#[tokio::test]
async fn a_file_replaced_while_it_is_read_ends_the_reading() {
    let (old, new) = (vec![1_u8; 3_000_000], vec![2_u8; 3_000_000]);
    let path = Path::new("/a");
    let whole = async |fake: &std::sync::Arc<FakeTree>| {
        let vfs = backend(fake, FULL, 3);
        let mut read = Vec::new();
        let mut stream = vfs.open_read(path).await?;
        let done = stream.read_to_end(&mut read).await;
        done.map_err(|error| rc_vfs::VfsError::from_io(error, path))?;
        Ok::<_, rc_vfs::VfsError>(read)
    };

    // The second window, and the last.
    for window in ["read /a 524288+", "read /a 2097152+"] {
        let fake = FakeTree::new();
        fake.file("/a", &old);
        fake.meanwhile(window, "/a", &new);
        let error = whole(&fake).await.expect_err(window);
        assert_eq!(error.code(), "plugin_file_changed", "{window}");
    }

    // Before the first look: what was read until then is not used.
    let fake = FakeTree::new();
    fake.file("/a", &old);
    fake.meanwhile("stat /a", "/a", &new);
    assert!(whole(&fake).await.expect("the new one") == new);

    // One answer is one version: nothing is looked up for a small file.
    let fake = FakeTree::new();
    fake.file("/a", b"small");
    assert_eq!(whole(&fake).await.expect("read"), b"small");
    assert_eq!(fake.calls().len(), 1, "{:?}", fake.calls());

    let fake = FakeTree::new();
    fake.file("/a", &old);
    let vfs = backend(&fake, FULL, 1);
    let mut stream = vfs.open_read_seekable(path).await.expect("open");
    fake.meanwhile("read", "/a", &new);
    let error = stream.read_u8().await.expect_err("another file");
    let error = rc_vfs::VfsError::from_io(error, path);
    assert_eq!(error.code(), "plugin_file_changed");
}

/// An answer that ends in the middle of the file is an error, not the file's end.
#[tokio::test]
async fn a_window_cut_short_is_not_the_end_of_the_file() {
    let fake = FakeTree::new();
    fake.file("/a", &long());
    let vfs = backend(&fake, FULL, 1);
    let path = Path::new("/a");
    let mut stream = vfs.open_read(path).await.expect("open");
    fake.cut_short.store(true, Ordering::SeqCst);
    let error = stream.read_to_end(&mut Vec::new()).await;
    let error = rc_vfs::VfsError::from_io(error.expect_err("cut"), path);
    assert_eq!(error.code(), "plugin_bad_output");
}

#[tokio::test]
async fn a_file_is_written_as_a_stream_or_kept_first() {
    let fake = FakeTree::new();
    let vfs = backend(&fake, FULL, 1);
    let bytes = long();
    let path = Path::new("/a");
    let mut out = vfs
        .open_write_sized(path, WriteMode::CreateNew, bytes.len() as u64)
        .await
        .expect("open");
    out.write_all(&bytes).await.expect("write");
    assert!(!fake.has("/a"), "nothing before the end");
    out.shutdown().await.expect("the plugin's yes");
    assert!(fake.bytes("/a").expect("written") == bytes);

    let taken = vfs.open_write(path, WriteMode::CreateNew).await.map(drop);
    assert_eq!(taken.expect_err("there already").code(), "already_exists");

    let mut out = vfs.open_write(path, WriteMode::Append).await.expect("open");
    out.write_all(b"end").await.expect("write");
    out.shutdown().await.expect("the plugin's yes");
    assert_eq!(fake.bytes("/a").expect("there").len(), bytes.len() + 3);
    assert_eq!(
        fake.calls().last().map(String::as_str),
        Some("write /a Append 3"),
        "the plugin knows the size first"
    );
}

#[tokio::test]
async fn a_name_taken_meanwhile_is_not_overwritten() {
    let fake = FakeTree::new();
    let vfs = backend(&fake, FULL, 1);
    let path = Path::new("/a");
    let mut out = vfs
        .open_write(path, WriteMode::CreateNew)
        .await
        .expect("open");
    out.write_all(b"mine").await.expect("write");
    fake.file("/a", b"theirs");
    let refused = out.shutdown().await.expect_err("taken");
    assert_eq!(
        rc_vfs::VfsError::from_io(refused, path).code(),
        "already_exists"
    );
    assert_eq!(fake.bytes("/a").as_deref(), Some(&b"theirs"[..]));
}

#[tokio::test]
async fn a_file_let_go_or_cut_short_is_no_file_in_a_tree_of_whole_writes() {
    let fake = FakeTree::new();
    let whole = TreeFeatures {
        append: false,
        whole_writes: true,
        ..FULL
    };
    let vfs = backend(&fake, whole, 1);
    let path = Path::new("/a");
    let mut out = vfs
        .open_write_sized(path, WriteMode::Truncate, 10)
        .await
        .expect("open");
    out.write_all(b"half").await.expect("write");
    drop(out);

    let mut out = vfs
        .open_write_sized(path, WriteMode::Truncate, 10)
        .await
        .expect("open");
    out.write_all(b"half").await.expect("write");
    assert!(out.shutdown().await.is_err());
    // The one store is free again: both calls ended.
    vfs.stat(Path::new("/")).await.expect("the top");
    assert!(!fake.has("/a"));
}

/// A source that grew since it was measured, an empty one too: the file it was to replace stays.
#[tokio::test]
async fn a_source_that_grew_replaces_nothing() {
    let whole = TreeFeatures {
        append: false,
        whole_writes: true,
        ..FULL
    };
    let (path, top) = (Path::new("/a"), Path::new("/"));
    for measured in [&b"grow"[..], b""] {
        let fake = FakeTree::new();
        fake.file("/a", b"the old file");
        let vfs = backend(&fake, whole, 1);
        let mut out = vfs
            .open_write_sized(path, WriteMode::Truncate, measured.len() as u64)
            .await
            .expect("open");
        out.write_all(measured).await.expect("what was measured");
        if measured.is_empty() {
            // On the one store: behind a write that would have started already.
            vfs.stat(top).await.expect("the top");
        } else {
            while count(&fake, "write") == 0 {
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        }
        out.write_all(b"n").await.expect_err("longer than it was");
        drop(out);
        // The one store is free again: the write ended.
        vfs.stat(top).await.expect("the top");
        assert_eq!(fake.bytes("/a").as_deref(), Some(&b"the old file"[..]));
    }

    let fake = FakeTree::new();
    fake.file("/a", b"the old file");
    let vfs = backend(&fake, whole, 1);
    let mut out = vfs
        .open_write_sized(path, WriteMode::Truncate, 0)
        .await
        .expect("open");
    out.shutdown().await.expect("the plugin's yes");
    assert_eq!(fake.bytes("/a").as_deref(), Some(&b""[..]));
    assert_eq!(count(&fake, "write"), 1);
}

#[tokio::test]
async fn a_call_nobody_waits_for_is_stopped_and_the_next_one_gets_a_store() {
    let fake = FakeTree::new();
    fake.file("/a", b"a");
    fake.hangs.store(true, Ordering::SeqCst);
    let vfs = backend(&fake, FULL, 1);
    let opening = vfs.open_read(Path::new("/a"));
    let gone = tokio::time::timeout(Duration::from_millis(30), opening).await;
    assert!(gone.is_err(), "it hangs");
    let next = tokio::time::timeout(Duration::from_secs(5), vfs.stat(Path::new("/a"))).await;
    next.expect("not behind the call given up").expect("there");
    assert_eq!(fake.opened.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn a_trap_ends_the_store_and_not_the_tree() {
    let fake = FakeTree::new();
    let vfs = backend(&fake, FULL, 1);
    let top = Path::new("/");
    vfs.stat(top).await.expect("the top");
    fake.trap.store(true, Ordering::SeqCst);
    assert_eq!(
        vfs.stat(top).await.expect_err("a trap").code(),
        "plugin_crashed"
    );
    vfs.stat(top).await.expect("the next store");
    assert_eq!(fake.opened.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn folders_are_made_and_deleted_level_by_level() {
    let fake = FakeTree::new();
    let vfs = backend(&fake, FULL, 1);
    vfs.mkdir(Path::new("/a/b/c"), true).await.expect("mkdir");
    vfs.mkdir(Path::new("/a/b"), true).await.expect("there");
    assert!(fake.has("/a/b/c"));
    fake.file("/a/b/f", b"").file("/a/g", b"");
    let full = vfs.remove_dir(Path::new("/a"), false).await;
    assert_eq!(full.expect_err("not empty").code(), "directory_not_empty");
    vfs.remove_dir(Path::new("/a"), true).await.expect("rm");
    assert!(!fake.has("/a") && !fake.has("/a/b/f"));
    let top = vfs.remove_dir(Path::new("/"), true).await;
    assert_eq!(top.expect_err("the top stays").code(), "invalid_path");
}

/// Only what a listing shows makes a folder "not empty": a refusal over what nobody sees stays one.
#[tokio::test]
async fn a_folder_refused_for_what_is_not_listed_stays_an_error() {
    let fake = FakeTree::new();
    fake.dir("/a").file("/a/f", b"");
    let vfs = backend(&fake, FULL, 1);
    fake.script(Listing {
        entries: vec![entry("no/name", PluginKind::File)],
        next: None,
    });
    let refused = vfs.remove_dir(Path::new("/a"), false).await;
    assert_eq!(refused.expect_err("not empty").code(), "plugin_failed");
    assert_eq!(count(&fake, "list"), 1);
}

#[tokio::test]
async fn what_the_features_do_not_name_is_refused_without_a_call() {
    let fake = FakeTree::new();
    fake.file("/a", b"a").dir("/d");
    let vfs = backend(&fake, TreeFeatures::default(), 1);
    let (a, b) = (Path::new("/a"), Path::new("/b"));
    let refused = [
        vfs.open_write(b, WriteMode::Truncate).await.map(drop),
        vfs.rename(a, b).await,
        vfs.mkdir(b, false).await,
        vfs.remove_file(a).await,
        vfs.remove_dir(Path::new("/d"), true).await,
        vfs.set_properties(
            a,
            PropertyChange {
                hidden: Some(true),
                ..PropertyChange::default()
            },
        )
        .await,
    ];
    for result in refused {
        assert_eq!(result.expect_err("no feature").code(), "unsupported");
    }
    assert!(fake.calls().is_empty(), "{:?}", fake.calls());

    let files_only = TreeFeatures {
        rename_folders: false,
        ..FULL
    };
    let vfs = backend(&fake, files_only, 1);
    vfs.rename(a, b).await.expect("a file");
    let folder = vfs.rename(Path::new("/d"), Path::new("/e")).await;
    assert_eq!(folder.expect_err("no folders").code(), "unsupported");
    assert_eq!(count(&fake, "rename"), 1);
}

#[tokio::test]
async fn attributes_and_times_are_set_one_by_one() {
    let fake = FakeTree::new();
    fake.file("/a", b"a").file("/b", b"b");
    let vfs = backend(&fake, FULL, 1);
    let a = Path::new("/a");
    for (hidden, readonly) in [(Some(true), None), (None, Some(true))] {
        let change = PropertyChange {
            hidden,
            readonly,
            ..PropertyChange::default()
        };
        vfs.set_properties(a, change).await.expect("set");
    }
    assert_eq!(fake.attributes("/a"), 0x3, "the other bit stays");
    vfs.set_mtime(a, UNIX_EPOCH).await.expect("set");
    let calls = fake.calls();
    assert!(
        calls
            .last()
            .is_some_and(|call| call.contains("1970-01-01T00:00:00"))
    );

    let taken = vfs.rename_no_replace(a, Path::new("/b")).await;
    assert_eq!(taken.expect_err("taken").code(), "already_exists");
    let entry = vfs.stat(a).await.expect("still there");
    assert_eq!((entry.name.as_str(), entry.kind), ("a", EntryKind::File));
}

#[tokio::test]
async fn a_plugins_own_failure_comes_with_its_words_and_its_kind_decides() {
    let fake = FakeTree::new();
    let vfs = backend(&fake, FULL, 1);
    let top = Path::new("/");
    fake.fail(
        Failure::coded(FailureKind::Other, "mem.region").with_param("region", "north\u{202e}"),
    );
    let error = vfs.list(top).await.expect_err("told to fail");
    assert_eq!(error.code(), "plugin_failed");
    let said = error.plugin_words().expect("its words");
    assert_eq!(
        (said.plugin.as_str(), said.text.as_str()),
        ("Memory", "The region is north")
    );

    let archived = |kind| Failure::coded(kind, "mem.archived");
    fake.fail(archived(FailureKind::AccessDenied));
    let error = vfs.open_read(Path::new("/a")).await.map(drop);
    let error = error.expect_err("told to fail");
    assert_eq!(error.code(), "permission_denied");
    assert!(error.plugin_words().is_some());

    fake.fail(archived(FailureKind::NotFound));
    let error = vfs.list(top).await.expect_err("told to fail");
    assert!(error.code() == "not_found" && error.plugin_words().is_some());
    fake.fail(archived(FailureKind::NotFound));
    let error = vfs.stat(top).await.expect_err("told to fail");
    assert!(
        matches!(error, rc_vfs::VfsError::NotFound { .. }),
        "who looks goes on by it"
    );

    fake.fail(Failure::coded(FailureKind::Other, "mem.unknown"));
    let error = vfs.list(top).await.expect_err("told to fail");
    assert!(error.code() == "plugin_failed" && error.plugin_words().is_none());
}

#[tokio::test]
async fn only_the_attended_backend_finds_somebody_who_answers() {
    let fake = FakeTree::new();
    fake.asks.store(true, Ordering::SeqCst);
    let quiet = backend(&fake, FULL, 1);
    quiet.list(Path::new("/")).await.expect("list");
    assert_eq!(fake.answered.load(Ordering::SeqCst), 0);
    let attended = quiet.attended().expect("a tree may ask");
    attended.list(Path::new("/")).await.expect("list");
    assert_eq!(fake.answered.load(Ordering::SeqCst), 1);
}
