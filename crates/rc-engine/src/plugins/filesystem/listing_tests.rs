use std::path::Path;

use rc_plugin_api::filesystem::{Entry, EntryKind, Listing};
use rc_vfs::Vfs as _;

use super::{
    super::test_support::{FULL, FakeTree, backend, entry},
    Names, entry_of,
};

fn files(names: &[&str]) -> Vec<Entry> {
    names
        .iter()
        .map(|name| entry(name, EntryKind::File))
        .collect()
}

fn taken(names: &mut Names, listed: &[&str]) -> Vec<String> {
    let entries = names.take(&files(listed)).expect("within the limit");
    entries.into_iter().map(|entry| entry.name).collect()
}

#[test]
fn a_name_that_is_no_entry_of_the_folder_is_dropped_and_counted() {
    let mut names = Names::new(true, 1000);
    let hostile = [
        "good.txt",
        "",
        ".",
        "..",
        "../up",
        "a/b",
        "a\\b",
        "bell\u{7}",
        "gpj\u{202e}.exe",
        "good.txt",
        "Good.txt",
    ];
    assert_eq!(taken(&mut names, &hostile), ["good.txt", "Good.txt"]);
    assert_eq!(names.dropped, 9);

    let mut names = Names::new(false, 1000);
    assert_eq!(taken(&mut names, &["A.txt", "a.TXT"]), ["A.txt"]);
    assert!(
        taken(&mut names, &["a.txt"]).is_empty(),
        "nor in a later batch"
    );
}

#[test]
fn a_folder_without_an_end_is_refused_whole() {
    let mut names = Names::new(true, 3);
    assert!(names.take(&files(&["a", "a"])).is_ok());
    assert!(names.take(&[]).is_ok(), "an empty batch counts as one");
    let refused = names.take(&[]).expect_err("more than three");
    assert_eq!(refused.code(), Some("plugin_listing_too_large"));
}

#[test]
fn sizes_times_and_kinds_are_taken_as_far_as_they_make_sense() {
    let listed = Entry {
        size: Some(7),
        modified: Some("2026-05-04T03:02:01Z".to_owned()),
        attributes: 0x3,
        ..entry("a", EntryKind::File)
    };
    let shown = entry_of(&listed, "a".to_owned());
    assert_eq!(shown.size, 7);
    assert!(shown.modified.is_some() && shown.hidden && shown.attributes.readonly);

    let odd = Entry {
        size: Some(u64::MAX),
        modified: Some("yesterday".to_owned()),
        ..entry("a", EntryKind::File)
    };
    let shown = entry_of(&odd, "a".to_owned());
    assert_eq!((shown.size, shown.modified), (0, None));

    let link = entry_of(&entry("l", EntryKind::Link), "l".to_owned());
    assert!(!link.is_dir_like(), "a link leads nowhere");
}

#[tokio::test]
async fn a_cursor_that_stays_the_same_ends_the_listing() {
    let fake = FakeTree::new();
    let vfs = backend(&fake, FULL, 1);
    for _ in 0..2 {
        fake.script(Listing {
            entries: files(&["a"]),
            next: Some("again".to_owned()),
        });
    }
    let error = vfs.list(Path::new("/")).await.expect_err("no end");
    assert_eq!(error.code(), "plugin_bad_output");
}

/// RC-130-26: what a listing leaves out is told beside its entries, over all its batches and
/// through the time limits every plugin tree runs under.
#[tokio::test]
async fn a_listing_tells_how_many_names_it_left_out() {
    let fake = FakeTree::new();
    let vfs = rc_vfs::TimeoutFs::new(
        std::sync::Arc::new(backend(&fake, FULL, 1)),
        rc_vfs::Timeouts::default(),
    );
    fake.script(Listing {
        entries: files(&["a", "x\u{202e}y"]),
        next: Some("more".to_owned()),
    });
    fake.script(Listing {
        entries: files(&["", "b"]),
        next: None,
    });
    let listed = vfs.list_counted(Path::new("/")).await.expect("listed");
    let names: Vec<_> = listed
        .entries
        .iter()
        .map(|entry| entry.name.as_str())
        .collect();
    assert_eq!((names, listed.left_out), (vec!["a", "b"], 2));
}
