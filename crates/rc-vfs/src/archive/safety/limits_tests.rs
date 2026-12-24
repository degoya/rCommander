//! The limits on names, depth and made-up directories, per format: an archive exactly at each
//! limit lists, one past it is refused. The limits are set small, the archives are ordinary.

use std::{io::Cursor, path::Path};

use sevenz_rust2::{ArchiveEntry, ArchiveWriter};

use super::ArchiveLimits;
use crate::{
    Vfs, VfsError,
    archive::{
        ArchiveFs, ArchiveSettings,
        test_support::{open_path, open_with, temp_file},
    },
};

fn within(limits: ArchiveLimits) -> ArchiveSettings {
    ArchiveSettings {
        limits,
        ..ArchiveSettings::default()
    }
}

/// The limit that refuses the listing, `None` when it lists.
async fn refused(fs: &ArchiveFs) -> Option<&'static str> {
    match fs.list(Path::new("/")).await {
        Ok(_) => None,
        Err(VfsError::ArchiveLimit { limit, .. }) => Some(limit),
        Err(error) => panic!("no limit: {error}"),
    }
}

/// The fixture `name` lists with the limit `set` makes of `most`, and not with one less.
async fn exactly(name: &str, limit: &str, most: u64, set: fn(&mut ArchiveLimits, u64)) {
    for (value, expected) in [(most, None), (most - 1, Some(limit))] {
        let mut limits = ArchiveLimits::default();
        set(&mut limits, value);
        let fs = open_with(name, within(limits)).await;
        assert_eq!(refused(&fs).await, expected, "{name}: {limit} {value}");
    }
}

/// The deepest path is `deep/nested/data.bin`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_path_too_deep_refuses_the_listing() {
    for name in ["tree.zip", "tree.7z", "tree.tar", "tree.tar.gz"] {
        exactly(name, "path depth", 3, |limits, most| {
            limits.max_depth = most;
        })
        .await;
    }
}

/// The longest name is `long/`, 120 letters and `.txt`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_name_too_long_refuses_the_listing() {
    for name in ["tree.zip", "tree.7z", "tree.tar", "tree.tar.gz"] {
        exactly(name, "name length", 129, |limits, most| {
            limits.max_name_len = most;
        })
        .await;
    }
}

/// The 7z states the four directories the others leave out, and none with a slash at its end.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn names_too_long_together_refuse_the_listing() {
    for (name, bytes) in [
        ("tree.zip", 267),
        ("tree.7z", 290),
        ("tree.tar", 267),
        ("tree.tar.gz", 267),
    ] {
        exactly(name, "length of all names", bytes, |limits, most| {
            limits.max_name_bytes = most;
        })
        .await;
    }
}

/// Eleven stored entries and the four directories only their paths name.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn directories_made_up_count_as_entries() {
    for name in ["tree.zip", "tree.tar", "tree.tar.gz"] {
        exactly(name, "entry count", 15, |limits, most| {
            limits.max_entries = most;
        })
        .await;
    }
}

/// The fixture `tree.7z` states every directory; this one holds a single entry, `a/b/c.txt`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn directories_made_up_count_as_entries_of_a_7z() {
    let mut writer = ArchiveWriter::new(Cursor::new(Vec::new())).expect("a writer");
    writer
        .push_archive_entry(ArchiveEntry::new_file("a/b/c.txt"), Some(&b"x"[..]))
        .expect("push");
    let bytes = writer.finish().expect("finish").into_inner();
    let (_dir, path) = temp_file("implied.7z", &bytes);
    for (max_entries, expected) in [(3, None), (2, Some("entry count"))] {
        let limits = ArchiveLimits {
            max_entries,
            ..ArchiveLimits::default()
        };
        let fs = open_path(path.clone(), within(limits)).await;
        assert_eq!(refused(&fs).await, expected, "{max_entries}");
    }
}

/// What the defaults allow is far past an ordinary archive: a path as long as Linux opens, a
/// million entries of 260 bytes.
#[test]
fn the_defaults_leave_ordinary_archives_alone() {
    let limits = ArchiveLimits::default();
    assert!(limits.max_depth >= 4096 / 2);
    assert!(limits.max_name_len >= u64::from(u16::MAX));
    assert!(limits.max_name_bytes >= limits.max_entries * 260);
    assert!(limits.max_header_bytes >= 1 << 20);
}
