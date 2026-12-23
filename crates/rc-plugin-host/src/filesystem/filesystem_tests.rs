//! The file-system kind (RC-120-41): a tree is listed in batches, read into the caller's sink and
//! changed when its manifest says so, and refused where its manifest does not. What a hostile one
//! tries is in `hostile_tests.rs`, what it asks in `ask_tests.rs`.

use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use rc_plugin_api::{
    filesystem::{EntryKind, FilesystemFeature, WriteMode},
    packer::ATTRIBUTE_MASK,
};
use rc_plugin_types::{Failure, FailureKind};

use super::{Asker, FilesystemOptions, FilesystemPlugin, FilesystemSession, NobodyAsks};
use crate::{
    BytesSource, ExecutionOutcome, MemorySink, SourceReader,
    failure::codes,
    manifest::parse_manifest,
    test_fixtures::{connection_manifest_text, filesystem_manifest},
    testbed::{
        SPIN_UNTIL_STOPPED, err_failure,
        filesystem::{
            BedEntry, Export, FilesystemBed, at_root, free, log_source, ok_listing, write_out,
        },
        inventory::InventoryBed,
        ok_unit,
    },
};

/// Every feature but `whole_writes`, which excludes `append`.
pub(super) const ALL: &str = r#""write", "append", "rename", "rename_folders", "mkdir", "delete", "set_mtime", "set_attributes", "free_space""#;

pub(super) fn plugin_with(features: &str, bed: &FilesystemBed) -> FilesystemPlugin {
    FilesystemPlugin::new(
        &filesystem_manifest(features),
        &bed.build(),
        FilesystemOptions::default(),
    )
    .expect("a file system plugin")
}

pub(super) fn plugin(bed: &FilesystemBed) -> FilesystemPlugin {
    plugin_with(ALL, bed)
}

pub(super) async fn open(plugin: &FilesystemPlugin) -> FilesystemSession {
    plugin
        .open(Arc::new(AtomicBool::new(false)))
        .await
        .expect("opened")
}

pub(super) fn nobody() -> Arc<dyn Asker> {
    Arc::new(NobodyAsks)
}

fn hello() -> Arc<dyn SourceReader> {
    Arc::new(BytesSource::new("a.txt", b"hello".to_vec()))
}

#[tokio::test]
async fn what_the_manifest_says_is_answered_without_a_call() {
    let plugin = plugin_with(r#""write""#, &FilesystemBed::new());
    assert_eq!(plugin.identity().plugin_type, "filesystem");
    assert_eq!(plugin.scheme(), "memfs");
    assert!(plugin.has(FilesystemFeature::Write));
    assert!(!plugin.has(FilesystemFeature::Append));
    assert!(plugin.case_sensitive());
    assert_eq!(plugin.max_concurrent(), 1);
    assert!(!plugin.health().is_suspended());
}

#[tokio::test]
async fn a_folder_is_listed_batch_by_batch() {
    let mut bed = FilesystemBed::new();
    let first = bed.entries(&[
        BedEntry::folder("docs"),
        BedEntry {
            modified: Some("2025-11-19T10:00:00Z"),
            attributes: 0x3,
            ..BedEntry::file("a.txt", 5)
        },
    ]);
    let second = bed.entries(&[BedEntry::file("b.txt", 7)]);
    let cursor = bed.data(b"page-2");
    // The cursor's tag is `list`'s third flattened parameter.
    let bed = bed.body(
        Export::List,
        format!(
            "(if (result i32) (local.get 2) (then {}) (else {}))",
            ok_listing(second, None),
            ok_listing(first, Some(cursor))
        ),
    );
    let mut session = open(&plugin(&bed)).await;
    let asker = nobody();
    let batch = session.list(&asker, "/", None).await.expect("listed");
    assert_eq!(batch.entries.len(), 2);
    assert_eq!(batch.entries[0].name, "docs");
    assert_eq!(batch.entries[0].kind, EntryKind::Folder);
    assert_eq!(batch.entries[0].size, None);
    assert_eq!(batch.entries[1].size, Some(5));
    assert_eq!(
        batch.entries[1].modified.as_deref(),
        Some("2025-11-19T10:00:00+00:00")
    );
    assert_eq!(batch.entries[1].attributes, 0x3);
    assert_eq!(batch.next.as_deref(), Some("page-2"));
    let batch = session
        .list(&asker, "/", batch.next.as_deref())
        .await
        .expect("the second batch");
    assert_eq!(batch.entries[0].name, "b.txt");
    assert_eq!(batch.next, None);
}

#[tokio::test]
async fn a_missing_path_is_the_plugins_answer_and_leaves_the_session_open() {
    let plugin = plugin(&FilesystemBed::new());
    let mut session = open(&plugin).await;
    let asker = nobody();
    let root = session.stat(&asker, "/").await.expect("the root");
    assert_eq!(root.kind, EntryKind::Folder);
    let missing = session.stat(&asker, "/nothing").await.expect_err("missing");
    assert_eq!(missing.kind, FailureKind::NotFound);
    assert_eq!(missing.code(), Some("tst.missing"));
    let missing = session
        .list(&asker, "/nothing", None)
        .await
        .expect_err("missing");
    assert_eq!(missing.kind, FailureKind::NotFound);
    assert!(!session.is_closed());
    // Ordinary answers are no records: only `open` is filed.
    let filed: Vec<_> = plugin
        .execution_log()
        .records(&plugin.identity().id)
        .iter()
        .map(|record| record.operation)
        .collect();
    assert_eq!(filed, ["open"]);
}

#[tokio::test]
async fn a_read_answers_the_hosts_count_of_the_bytes() {
    let mut bed = FilesystemBed::new();
    let hello = bed.data(b"hello");
    let file = bed.entry(&BedEntry::file("a.txt", 5));
    let bed = bed
        .body(
            Export::Read,
            format!("{}\n{}", write_out(0, hello), ok_unit()),
        )
        .body(Export::Stat, file);
    let mut session = open(&plugin(&bed)).await;
    let asker = nobody();
    // The range asked for, one longer than what is there, and the whole file by its size.
    for length in [Some(5), Some(100), None] {
        let sink = MemorySink::new();
        let read = session
            .read(&asker, "/a.txt", 0, length, Box::new(sink.clone()))
            .await
            .expect("read");
        assert_eq!(read, 5, "{length:?}");
        assert_eq!(sink.contents(), b"hello");
    }
}

#[tokio::test]
async fn a_write_reads_the_callers_source() {
    let mut bed = FilesystemBed::new();
    let level = bed.data(b"debug");
    let bed = bed.body(Export::Write, log_source(level));
    let mut session = open(&plugin(&bed)).await;
    for mode in [WriteMode::CreateNew, WriteMode::Truncate, WriteMode::Append] {
        session
            .write(&nobody(), "/a.txt", mode, hello())
            .await
            .expect("written");
    }
}

/// Traps unless the write's mode - its third flattened parameter - is `wanted`.
fn write_expecting(wanted: u32) -> String {
    format!(
        "(if (i32.ne (local.get 2) (i32.const {wanted})) (then unreachable))\n{}",
        ok_unit()
    )
}

#[tokio::test]
async fn each_write_mode_arrives_as_itself() {
    for (mode, wanted) in [
        (WriteMode::CreateNew, 0),
        (WriteMode::Truncate, 1),
        (WriteMode::Append, 2),
    ] {
        let bed = FilesystemBed::new().body(Export::Write, write_expecting(wanted));
        let mut session = open(&plugin(&bed)).await;
        session
            .write(&nobody(), "/a.txt", mode, hello())
            .await
            .expect("the mode it expects");
    }
}

#[tokio::test]
async fn the_small_changes_reach_the_plugin() {
    // `rename`'s last parameter is `replace`; `set-attributes`' is held to the contract's bits.
    let bed = FilesystemBed::new()
        .body(
            Export::Rename,
            format!(
                "(if (i32.eqz (local.get 4)) (then unreachable))\n{}",
                ok_unit()
            ),
        )
        .body(
            Export::SetAttributes,
            format!(
                "(if (i32.ne (local.get 2) (i32.const {ATTRIBUTE_MASK})) (then unreachable))\n{}",
                ok_unit()
            ),
        )
        .body(Export::FreeSpace, free(Some(4096)));
    let mut session = open(&plugin(&bed)).await;
    let asker = nobody();
    session.mkdir(&asker, "/docs").await.expect("mkdir");
    session
        .rename(&asker, "/a", "/b", true)
        .await
        .expect("rename");
    session.remove_file(&asker, "/b").await.expect("removed");
    session.remove_dir(&asker, "/docs").await.expect("removed");
    session
        .set_mtime(&asker, "/a", "2025-11-19T10:00:00+00:00")
        .await
        .expect("the time");
    session
        .set_attributes(&asker, "/a", u32::MAX)
        .await
        .expect("the attributes");
    let free = session.free_space(&asker, "/").await.expect("asked");
    assert_eq!(free, Some(4096));
}

fn refused_as_missing(result: Result<(), Failure>, feature: &str) {
    let refused = result.expect_err(feature);
    assert_eq!(refused.kind, FailureKind::NotSupported);
    assert_eq!(refused.code(), Some(codes::PLUGIN_FEATURE_MISSING));
    assert_eq!(
        refused.params.get("feature").map(String::as_str),
        Some(feature)
    );
}

/// Every changing export would crash; the host refuses before it calls one.
#[tokio::test]
async fn what_the_manifest_does_not_name_is_refused_before_the_plugin_runs() {
    let mut bed = FilesystemBed::new();
    for export in [
        Export::Write,
        Export::Rename,
        Export::Mkdir,
        Export::RemoveFile,
        Export::RemoveDir,
        Export::SetMtime,
        Export::SetAttributes,
        Export::FreeSpace,
    ] {
        bed = bed.body(export, crate::testbed::TRAP);
    }
    let plugin = plugin_with("", &bed);
    let mut session = open(&plugin).await;
    let asker = nobody();
    let s = &mut session;
    refused_as_missing(
        s.write(&asker, "/a", WriteMode::CreateNew, hello()).await,
        "write",
    );
    refused_as_missing(
        s.write(&asker, "/a", WriteMode::Truncate, hello()).await,
        "write",
    );
    refused_as_missing(
        s.write(&asker, "/a", WriteMode::Append, hello()).await,
        "append",
    );
    refused_as_missing(s.rename(&asker, "/a", "/b", false).await, "rename");
    refused_as_missing(s.mkdir(&asker, "/a").await, "mkdir");
    refused_as_missing(s.remove_file(&asker, "/a").await, "delete");
    refused_as_missing(s.remove_dir(&asker, "/a").await, "delete");
    refused_as_missing(s.set_mtime(&asker, "/a", "").await, "set_mtime");
    refused_as_missing(s.set_attributes(&asker, "/a", 1).await, "set_attributes");
    refused_as_missing(s.free_space(&asker, "/").await.map(|_| ()), "free_space");
    assert!(!session.is_closed());
    assert_eq!(
        plugin.execution_log().records(&plugin.identity().id).len(),
        1,
        "only `open`"
    );
}

/// `append` is a feature of its own: `write` alone does not allow it.
#[tokio::test]
async fn write_alone_does_not_append() {
    let mut session = open(&plugin_with(r#""write""#, &FilesystemBed::new())).await;
    let asker = nobody();
    session
        .write(&asker, "/a", WriteMode::Truncate, hello())
        .await
        .expect("written");
    refused_as_missing(
        session
            .write(&asker, "/a", WriteMode::Append, hello())
            .await,
        "append",
    );
}

#[tokio::test]
async fn the_callers_flag_stops_a_call_and_refuses_the_next() {
    let mut bed = FilesystemBed::new();
    let code = bed.data(b"tst.stopped");
    // `list` waits for `should-stop` and then answers by itself, as a well-behaved plugin does.
    let waits = SPIN_UNTIL_STOPPED.replace(" unreachable", "");
    let bed = bed.body(
        Export::List,
        at_root(
            &format!("{waits}\n{}", err_failure(6, code)),
            &err_failure(6, code),
        ),
    );
    let mut session = open(&plugin(&bed)).await;
    let flag = session.cancellation();
    let raised = Arc::clone(&flag);
    let stopper = tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(50)).await;
        raised.store(true, Ordering::Relaxed);
    });
    let asker = nobody();
    let stopped = session.list(&asker, "/", None).await.expect_err("stopped");
    stopper.await.expect("the stopper");
    assert_eq!(stopped.kind, FailureKind::Cancelled);
    assert!(!session.is_closed(), "it ended by itself");
    let refused = session.stat(&asker, "/").await.expect_err("still stopped");
    assert_eq!(refused.code(), Some(codes::PLUGIN_CANCELLED));
    flag.store(false, Ordering::Relaxed);
    session.stat(&asker, "/").await.expect("goes on");
}

#[tokio::test]
async fn a_failed_call_is_filed_with_its_outcome() {
    let bed = FilesystemBed::new().body(Export::Mkdir, crate::testbed::TRAP);
    let plugin = plugin(&bed);
    let mut session = open(&plugin).await;
    let crashed = session.mkdir(&nobody(), "/a").await.expect_err("crashed");
    assert_eq!(crashed.code(), Some(codes::PLUGIN_CRASHED));
    assert!(session.is_closed());
    let records = plugin.execution_log().records(&plugin.identity().id);
    assert!(
        records
            .iter()
            .any(|record| record.operation == "mkdir" && record.outcome == ExecutionOutcome::Crash)
    );
}

#[test]
fn a_component_of_another_world_is_no_file_system() {
    let refused = FilesystemPlugin::new(
        &filesystem_manifest(ALL),
        &InventoryBed::new().build(),
        FilesystemOptions::default(),
    )
    .err()
    .expect("refused");
    assert_eq!(refused.code(), Some(codes::PLUGIN_INVALID));
}

/// A connection has the same export and its own plugin type: it is not run without its server.
#[test]
fn a_connections_manifest_is_no_file_system() {
    let manifest = parse_manifest(connection_manifest_text().as_bytes()).expect("a manifest");
    let refused = FilesystemPlugin::new(
        &manifest,
        &FilesystemBed::new().build(),
        FilesystemOptions::default(),
    )
    .err()
    .expect("refused");
    assert_eq!(refused.code(), Some(codes::PLUGIN_INVALID));
}
