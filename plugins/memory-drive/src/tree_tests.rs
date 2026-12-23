//! The drive's rules: what is written is read back, a full drive refuses, nothing is lost by a
//! rename, and every bound holds.

use rc_plugin_kit::{
    test_support::{TestSource, VecSink, source},
    types::{Failure, FailureKind},
};

use super::{BATCH, CAPACITY, MAX_ENTRIES, Mode, Tree, VERSION_CHANGED};
use crate::codes;

const NOW: u64 = 1_763_546_400;

fn put(tree: &mut Tree, path: &str, text: &str) {
    tree.write(path, Mode::CreateNew, &mut source(text), NOW)
        .expect("written");
}

fn read(tree: &Tree, path: &str, offset: u64, length: Option<u64>) -> Vec<u8> {
    let mut out = VecSink(Vec::new());
    tree.read(path, offset, length, &mut out).expect("read");
    out.0
}

fn names(tree: &Tree, path: &str) -> Vec<String> {
    let (entries, next) = tree.list(path, None).expect("listed");
    assert_eq!(next, None);
    entries.into_iter().map(|entry| entry.name).collect()
}

fn refused<T: std::fmt::Debug>(result: Result<T, Failure>, kind: FailureKind, code: Option<&str>) {
    let failure = result.expect_err("refused");
    assert_eq!(failure.kind, kind);
    assert_eq!(failure.code.as_deref(), code);
}

#[test]
fn a_file_is_written_listed_and_read_in_parts() {
    let mut tree = Tree::default();
    put(&mut tree, "/a.txt", "hello world");
    let entry = tree.stat("/a.txt").expect("there");
    assert_eq!(entry.name, "a.txt");
    assert_eq!(entry.size, Some(11));
    assert_eq!(entry.modified, "2025-11-19T10:00:00+00:00");
    assert_eq!(read(&tree, "/a.txt", 0, None), b"hello world");
    assert_eq!(read(&tree, "/a.txt", 6, Some(3)), b"wor");
    assert_eq!(read(&tree, "/a.txt", 6, Some(u64::MAX)), b"world");
    assert_eq!(read(&tree, "/a.txt", 11, None), b"");
    assert_eq!(read(&tree, "/a.txt", u64::MAX, Some(1)), b"");
    assert_eq!(tree.free(), CAPACITY - 11);
}

/// Blocks are filled across several appends and read across their borders.
#[test]
fn an_append_continues_a_file() {
    let mut tree = Tree::default();
    let part = |byte: u8| TestSource::new(vec![byte; 700_000]);
    tree.write("/a", Mode::CreateNew, &mut part(1), NOW)
        .expect("written");
    for byte in [2, 3] {
        tree.write("/a", Mode::Append, &mut part(byte), NOW)
            .expect("continued");
    }
    assert_eq!(tree.stat("/a").expect("there").size, Some(2_100_000));
    assert_eq!(read(&tree, "/a", 699_999, Some(2)), [1, 2]);
    assert_eq!(read(&tree, "/a", 1_399_999, Some(2)), [2, 3]);
    assert_eq!(read(&tree, "/a", 0, None).len(), 2_100_000);
    refused(
        tree.write("/b", Mode::Append, &mut source("x"), NOW),
        FailureKind::NotFound,
        None,
    );
}

#[test]
fn a_taken_name_is_kept_or_replaced_as_the_mode_says() {
    let mut tree = Tree::default();
    put(&mut tree, "/a", "old text");
    tree.set_attributes("/a", 2).expect("set");
    refused(
        tree.write("/a", Mode::CreateNew, &mut source("new"), NOW),
        FailureKind::Exists,
        None,
    );
    assert_eq!(read(&tree, "/a", 0, None), b"old text");
    tree.write("/a", Mode::Truncate, &mut source("new"), NOW)
        .expect("replaced");
    assert_eq!(read(&tree, "/a", 0, None), b"new");
    assert_eq!(tree.stat("/a").expect("there").attributes, 2);
    assert_eq!(tree.free(), CAPACITY - 3);
}

#[test]
fn a_file_that_does_not_fit_is_refused_before_anything_is_lost() {
    let mut tree = Tree::default();
    put(&mut tree, "/a", "kept");
    let mut large = TestSource::new(vec![0_u8; CAPACITY as usize + 1]);
    refused(
        tree.write("/a", Mode::Truncate, &mut large, NOW),
        FailureKind::Io,
        Some(codes::FULL),
    );
    assert_eq!(large.reads, 0);
    assert_eq!(read(&tree, "/a", 0, None), b"kept");
    // What a replaced file took counts as free for its successor.
    let mut whole = TestSource::new(vec![0_u8; CAPACITY as usize]);
    tree.write("/a", Mode::Truncate, &mut whole, NOW)
        .expect("just fits");
    assert_eq!(tree.free(), 0);
    refused(
        tree.write("/b", Mode::CreateNew, &mut source("x"), NOW),
        FailureKind::Io,
        Some(codes::FULL),
    );
    tree.remove_file("/a").expect("removed");
    assert_eq!(tree.free(), CAPACITY);
}

#[test]
fn a_stopped_write_ends_and_counts_what_arrived() {
    let mut tree = Tree::default();
    let mut slow = TestSource::new(vec![7_u8; 3 * 1024 * 1024]);
    slow.stop_after = Some(1);
    refused(
        tree.write("/a", Mode::CreateNew, &mut slow, NOW),
        FailureKind::Cancelled,
        None,
    );
    assert_eq!(tree.stat("/a").expect("a part").size, Some(1024 * 1024));
    assert_eq!(tree.free(), CAPACITY - 1024 * 1024);
}

#[test]
fn a_folder_lists_what_is_in_it_and_nothing_below() {
    let mut tree = Tree::default();
    for folder in ["/docs", "/docs/old", "/docs.d"] {
        tree.mkdir(folder, NOW).expect("made");
    }
    put(&mut tree, "/docs/a", "1");
    put(&mut tree, "/docs/old/b", "2");
    assert_eq!(names(&tree, "/"), ["docs", "docs.d"]);
    assert_eq!(names(&tree, "/docs"), ["a", "old"]);
    assert_eq!(names(&tree, "/docs.d"), Vec::<String>::new());
    refused(tree.list("/gone", None), FailureKind::NotFound, None);
    refused(
        tree.list("/docs/a", None),
        FailureKind::NotFound,
        Some(codes::WRONG_KIND),
    );
    assert!(tree.stat("/").expect("the root").folder);
}

#[test]
fn a_large_folder_comes_in_batches_that_end() {
    let mut tree = Tree::default();
    for index in 0..BATCH * 2 {
        put(&mut tree, &format!("/{index:05}"), "");
    }
    let (first, next) = tree.list("/", None).expect("the first");
    assert_eq!(first.len(), BATCH);
    let (second, end) = tree.list("/", next.as_deref()).expect("the second");
    assert_eq!(second.len(), BATCH);
    assert_eq!(second[0].name, format!("{BATCH:05}"));
    assert_eq!(end, None, "a full last batch names no further one");
}

#[test]
fn a_folder_is_renamed_with_everything_in_it() {
    let mut tree = Tree::default();
    tree.mkdir("/a", NOW).expect("made");
    tree.mkdir("/a/b", NOW).expect("made");
    tree.mkdir("/ab", NOW).expect("made");
    put(&mut tree, "/a/b/c", "text");
    tree.rename("/a", "/z", false).expect("renamed");
    assert_eq!(names(&tree, "/"), ["ab", "z"]);
    assert_eq!(read(&tree, "/z/b/c", 0, None), b"text");
    refused(
        tree.rename("/z", "/z/b/z", false),
        FailureKind::BadData,
        Some(codes::INTO_ITSELF),
    );
    refused(tree.rename("/z", "/ab", true), FailureKind::Exists, None);
    refused(
        tree.rename("/gone", "/y", false),
        FailureKind::NotFound,
        None,
    );
}

#[test]
fn a_file_is_renamed_over_another_only_when_asked() {
    let mut tree = Tree::default();
    put(&mut tree, "/a", "first");
    put(&mut tree, "/b", "second");
    refused(tree.rename("/a", "/b", false), FailureKind::Exists, None);
    tree.rename("/a", "/a", false).expect("nothing to do");
    tree.rename("/a", "/b", true).expect("replaced");
    assert_eq!(names(&tree, "/"), ["b"]);
    assert_eq!(read(&tree, "/b", 0, None), b"first");
    assert_eq!(tree.free(), CAPACITY - 5);
}

#[test]
fn only_an_empty_folder_and_only_a_file_are_removed() {
    let mut tree = Tree::default();
    tree.mkdir("/a", NOW).expect("made");
    put(&mut tree, "/a/b", "x");
    refused(
        tree.remove_dir("/a"),
        FailureKind::Other,
        Some(codes::NOT_EMPTY),
    );
    refused(
        tree.remove_file("/a"),
        FailureKind::NotFound,
        Some(codes::WRONG_KIND),
    );
    refused(
        tree.remove_dir("/a/b"),
        FailureKind::NotFound,
        Some(codes::WRONG_KIND),
    );
    refused(tree.remove_dir("/"), FailureKind::NotFound, None);
    tree.remove_file("/a/b").expect("removed");
    tree.remove_dir("/a").expect("removed");
    assert_eq!(names(&tree, "/"), Vec::<String>::new());
}

#[test]
fn a_time_and_attributes_are_kept() {
    let mut tree = Tree::default();
    put(&mut tree, "/a", "x");
    let time = "2001-02-03T04:05:06.5+00:00";
    tree.set_mtime("/a", time.to_owned()).expect("set");
    tree.set_attributes("/a", 0x21).expect("set");
    let entry = tree.stat("/a").expect("there");
    assert_eq!((entry.modified.as_str(), entry.attributes), (time, 0x21));
    refused(
        tree.set_mtime("/b", time.to_owned()),
        FailureKind::NotFound,
        None,
    );
}

#[test]
fn names_and_places_no_drive_has_are_refused() {
    let mut tree = Tree::default();
    put(&mut tree, "/file", "x");
    for path in ["/..", "/a\\b", "/a/", "a", ""] {
        refused(
            tree.mkdir(path, NOW),
            FailureKind::BadData,
            Some(codes::NAME),
        );
    }
    refused(tree.mkdir("/", NOW), FailureKind::Exists, None);
    refused(tree.mkdir("/gone/a", NOW), FailureKind::NotFound, None);
    refused(
        tree.mkdir("/file/a", NOW),
        FailureKind::NotFound,
        Some(codes::WRONG_KIND),
    );
    for path in ["/../file", "/./file", "//file"] {
        refused(tree.stat(path), FailureKind::NotFound, None);
    }
}

#[test]
fn the_drive_holds_a_bounded_number_of_entries() {
    let mut tree = Tree::default();
    for index in 0..MAX_ENTRIES {
        tree.mkdir(&format!("/{index}"), NOW).expect("made");
    }
    refused(tree.mkdir("/more", NOW), FailureKind::Io, Some(codes::FULL));
    // A rename adds none.
    tree.rename("/1", "/more", false).expect("renamed");
}

/// Size and time stay the same all along: each write is a version of its own, the same text too.
#[test]
fn every_write_is_another_version() {
    let mut tree = Tree::salted(&[0xa5, 1]);
    let version = |tree: &Tree, path: &str| {
        let version = tree.version(path).expect("there");
        version.expect("a file has one")
    };
    put(&mut tree, "/a", "one");
    let first = version(&tree, "/a");
    assert_eq!(first, "a501-1");
    tree.still("/a", &first).expect("the same");
    for (mode, text) in [
        (Mode::Truncate, "two"),
        (Mode::Truncate, "one"),
        (Mode::Append, ""),
    ] {
        let before = version(&tree, "/a");
        tree.write("/a", mode, &mut source(text), NOW)
            .expect("written");
        assert_ne!(version(&tree, "/a"), before, "{mode:?}");
        for gone in [&first, &before] {
            refused(
                tree.still("/a", gone),
                FailureKind::Io,
                Some(VERSION_CHANGED),
            );
        }
    }
    // A rename and a time change no contents; what is renamed there is another file.
    let last = version(&tree, "/a");
    tree.set_mtime("/a", "2025-11-19T10:00:01+00:00".to_owned())
        .expect("set");
    tree.rename("/a", "/b", false).expect("renamed");
    assert_eq!(version(&tree, "/b"), last);
    refused(tree.still("/a", &last), FailureKind::NotFound, None);
    put(&mut tree, "/a", "one");
    assert_ne!(version(&tree, "/a"), last);
}

#[test]
fn a_folder_has_no_version_and_another_drive_has_others() {
    let mut tree = Tree::salted(&[1]);
    tree.mkdir("/docs", NOW).expect("made");
    assert_eq!(tree.version("/"), Ok(None));
    assert_eq!(tree.version("/docs"), Ok(None));
    refused(tree.version("/gone"), FailureKind::NotFound, None);
    put(&mut tree, "/a", "x");
    let mut next = Tree::salted(&[2]);
    put(&mut next, "/a", "x");
    assert_ne!(tree.version("/a"), next.version("/a"));
}
