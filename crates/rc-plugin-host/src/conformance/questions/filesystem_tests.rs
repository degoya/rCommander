//! What the question of a tree of files makes of trees that answer it wrongly.

use rc_plugin_api::filesystem::VERSION_CHANGED;

use super::tree;
use crate::{
    FilesystemOptions, FilesystemPlugin,
    test_fixtures::filesystem_manifest,
    testbed::{
        TRAP, err_failure,
        filesystem::{
            BedEntry, Export, FilesystemBed, NOT_FOUND, at_root, ok_listing, ok_version,
            write_out_version,
        },
        ok_unit,
        packer::open_failure,
    },
};

async fn asked(bed: &FilesystemBed) -> Result<(), String> {
    let plugin = FilesystemPlugin::new(
        &filesystem_manifest(""),
        &bed.build(),
        FilesystemOptions::default(),
    )
    .expect("a file system plugin");
    tree(&plugin).await
}

#[tokio::test]
async fn an_empty_tree_answers_it() {
    assert_eq!(asked(&FilesystemBed::new()).await, Ok(()));
}

#[tokio::test]
async fn a_root_that_is_no_folder_or_not_there_fails() {
    let mut bed = FilesystemBed::new();
    let file = bed.entry(&BedEntry::file("/", 1));
    let detail = asked(&bed.body(Export::Stat, file))
        .await
        .expect_err("a file");
    assert!(detail.contains("folder"), "{detail}");

    let mut bed = FilesystemBed::new();
    let code = bed.data(b"tst.gone");
    let detail = asked(&bed.body(Export::Stat, open_failure(NOT_FOUND, code)))
        .await
        .expect_err("no root");
    assert!(detail.contains("tst.gone"), "{detail}");
}

#[tokio::test]
async fn a_listing_that_repeats_itself_fails() {
    let mut bed = FilesystemBed::new();
    let cursor = bed.data(b"again");
    let detail = asked(&bed.body(Export::List, ok_listing((0, 0), Some(cursor))))
        .await
        .expect_err("no end");
    assert!(detail.contains("cursor_unchanged"), "{detail}");
}

#[tokio::test]
async fn a_tree_that_finds_everything_fails() {
    let mut bed = FilesystemBed::new();
    let folder = bed.entry(&BedEntry::folder("x"));
    let detail = asked(&bed.body(Export::Stat, folder))
        .await
        .expect_err("found");
    assert!(detail.contains("missing"), "{detail}");
}

/// `access-denied` for a path that is not there would make every copy fail.
#[tokio::test]
async fn a_missing_path_under_another_kind_fails() {
    let mut bed = FilesystemBed::new();
    let code = bed.data(b"tst.denied");
    let root = bed.entry(&BedEntry::folder("/"));
    let bed = bed.body(Export::Stat, at_root(&root, &open_failure(2, code)));
    let detail = asked(&bed).await.expect_err("another kind");
    assert!(detail.contains("not-found"), "{detail}");
}

/// A missing path is answered as one; `/../...`, which no caller sends, crashes or is found.
#[tokio::test]
async fn a_hostile_path_that_crashes_or_is_found_fails() {
    for (found, expected) in [(false, "plugin_crashed"), (true, "finds something")] {
        let mut bed = FilesystemBed::new();
        let code = bed.data(b"tst.missing");
        let root = bed.entry(&BedEntry::folder("/"));
        let hostile = if found { root.clone() } else { TRAP.to_owned() };
        // The second byte of the path: `.` for `/../...`.
        let other = format!(
            "(if (result i32) (i32.eq (i32.load8_u offset=1 (local.get 0)) (i32.const 46))\n\
             (then {hostile})\n(else {}))",
            open_failure(NOT_FOUND, code)
        );
        let bed = bed.body(Export::Stat, at_root(&root, &other));
        let detail = asked(&bed).await.expect_err("a hostile path");
        assert!(detail.contains(expected), "{detail}");
    }
}

#[tokio::test]
async fn a_component_that_crashes_fails() {
    let bed = FilesystemBed::new().body(Export::List, TRAP);
    let detail = asked(&bed).await.expect_err("crashed");
    assert!(detail.contains("plugin_crashed"), "{detail}");
}

/// A copy pinned to one version relies on a plugin that refuses every other one.
#[tokio::test]
async fn a_tree_that_reads_any_version_fails() {
    // Refused, refused after a byte, refused as something else, read.
    for (writes, code, expected) in [
        (false, Some(VERSION_CHANGED), None),
        (true, Some(VERSION_CHANGED), Some("wrote bytes")),
        (false, Some("tst.other"), Some("tst.other")),
        (true, None, Some("reads a version")),
    ] {
        let mut bed = FilesystemBed::new();
        let version = bed.data(b"v1");
        let byte = bed.data(b"x");
        let failure = code.map(|code| err_failure(7, bed.data(code.as_bytes())));
        let missing = bed.data(b"tst.missing");
        let files = bed.entries(&[BedEntry::folder("docs"), BedEntry::file("a.txt", 1)]);
        let written = if writes {
            write_out_version(0, byte)
        } else {
            String::new()
        };
        let read = format!("{written}\n{}", failure.unwrap_or_else(ok_unit));
        let bed = bed
            .body(
                Export::List,
                at_root(&ok_listing(files, None), &err_failure(NOT_FOUND, missing)),
            )
            .body(Export::StatVersion, ok_version(version))
            .body(Export::ReadVersion, read);
        match (asked(&bed).await, expected) {
            (Ok(()), None) => {}
            (Err(detail), Some(expected)) => assert!(detail.contains(expected), "{detail}"),
            (answer, expected) => panic!("{answer:?} for {expected:?}"),
        }
    }
}
