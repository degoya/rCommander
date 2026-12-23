//! *A hostile tree of files* (RC-120-41): one that never answers, lists without end, writes more
//! than was asked or somewhere else changes nothing outside its own answer, and the caller is told.

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use rc_plugin_api::filesystem::WriteMode;
use rc_plugin_types::Failure;

use super::tests::{nobody, open, plugin};
use crate::{
    BytesSource, MemorySink,
    failure::codes,
    testbed::{
        SPIN, TRAP,
        filesystem::{
            BedEntry, Export, FilesystemBed, free, many_entries, ok_listing, read_nothing_forever,
            write_more_than_a_window, write_nothing_forever, write_out,
        },
        ok_unit,
    },
};

/// A call that never answers ends within this: its second, and room for a busy machine.
const SOON: Duration = Duration::from_secs(20);

fn ran_out(failed: &Failure) {
    assert!(
        matches!(
            failed.code(),
            Some(codes::PLUGIN_TIMED_OUT | codes::PLUGIN_OUT_OF_FUEL)
        ),
        "{failed:?}"
    );
}

fn what(failed: &Failure) -> &str {
    assert_eq!(failed.code(), Some(codes::PLUGIN_BAD_OUTPUT));
    failed.params.get("what").map_or("", String::as_str)
}

/// `read` with `body` of five bytes asked for; the result and what reached the caller's sink.
async fn read_five(bed: FilesystemBed, body: String) -> (Result<u64, Failure>, Vec<u8>, bool) {
    let mut session = open(&plugin(&bed.body(Export::Read, body))).await;
    let sink = MemorySink::new();
    let result = session
        .read(&nobody(), "/a", 0, Some(5), Box::new(sink.clone()))
        .await;
    (result, sink.contents(), session.is_closed())
}

#[tokio::test]
async fn a_batch_over_the_cap_is_refused() {
    let full = FilesystemBed::new().body(Export::List, many_entries(4096));
    let mut session = open(&plugin(&full)).await;
    let batch = session.list(&nobody(), "/", None).await.expect("just fits");
    assert_eq!(batch.entries.len(), 4096);

    let over = FilesystemBed::new().body(Export::List, many_entries(4097));
    let mut session = open(&plugin(&over)).await;
    let refused = session
        .list(&nobody(), "/", None)
        .await
        .expect_err("too many at once");
    assert_eq!(refused.code(), Some(codes::PLUGIN_LISTING_TOO_LARGE));
    assert!(!session.is_closed());
}

#[tokio::test]
async fn a_cursor_that_does_not_move_ends_the_listing() {
    let mut bed = FilesystemBed::new();
    let cursor = bed.data(b"again");
    let bed = bed.body(Export::List, ok_listing((0, 0), Some(cursor)));
    let mut session = open(&plugin(&bed)).await;
    let asker = nobody();
    let first = session.list(&asker, "/", None).await.expect("once");
    let refused = session
        .list(&asker, "/", first.next.as_deref())
        .await
        .expect_err("the same batch again");
    assert_eq!(what(&refused), "cursor_unchanged");
}

#[tokio::test]
async fn every_call_that_never_answers_ends_and_closes_the_session() {
    let asker = nobody();
    for export in [Export::List, Export::Stat, Export::Mkdir, Export::FreeSpace] {
        let mut session = open(&plugin(&FilesystemBed::new().body(export, SPIN))).await;
        let started = Instant::now();
        let failed = match export {
            Export::List => session.list(&asker, "/", None).await.map(|_| ()),
            Export::Stat => session.stat(&asker, "/").await.map(|_| ()),
            Export::Mkdir => session.mkdir(&asker, "/a").await,
            _ => session.free_space(&asker, "/").await.map(|_| ()),
        }
        .expect_err("never answered");
        ran_out(&failed);
        assert!(started.elapsed() < SOON, "{export:?}");
        assert!(session.is_closed(), "{export:?}");
        let after = session.stat(&asker, "/").await.expect_err("closed");
        assert_eq!(after.code(), Some(codes::PLUGIN_SESSION_CLOSED));
    }
}

#[tokio::test]
async fn a_read_or_write_that_moves_no_byte_ends_at_the_idle_deadline() {
    for body in [SPIN.to_owned(), write_nothing_forever()] {
        let started = Instant::now();
        let (result, _, closed) = read_five(FilesystemBed::new(), body).await;
        ran_out(&result.expect_err("stopped"));
        assert!(started.elapsed() < SOON);
        assert!(closed);
    }
    for body in [SPIN.to_owned(), read_nothing_forever()] {
        let mut session = open(&plugin(&FilesystemBed::new().body(Export::Write, body))).await;
        let started = Instant::now();
        let source = Arc::new(BytesSource::new("a", b"hello".to_vec()));
        let failed = session
            .write(&nobody(), "/a", WriteMode::Truncate, source)
            .await
            .expect_err("stopped");
        ran_out(&failed);
        assert!(started.elapsed() < SOON);
        assert!(session.is_closed());
    }
}

#[tokio::test]
async fn a_read_past_its_length_fails_whatever_the_plugin_answers() {
    let mut bed = FilesystemBed::new();
    let long = bed.data(b"hello!");
    let (result, contents, closed) =
        read_five(bed, format!("{}\n{}", write_out(0, long), ok_unit())).await;
    let refused = result.expect_err("a byte too many");
    assert_eq!(refused.code(), Some(codes::PLUGIN_OUTPUT_TOO_LARGE));
    assert!(contents.is_empty());
    assert!(!closed);
}

/// Without a length the file's own size is the limit.
#[tokio::test]
async fn a_read_past_the_files_size_fails() {
    let mut bed = FilesystemBed::new();
    let hello = bed.data(b"hello");
    let file = bed.entry(&BedEntry::file("a", 7));
    let bed = bed.body(Export::Stat, file).body(
        Export::Read,
        format!("{}\n{}", write_out(0, hello), ok_unit()),
    );
    let mut session = open(&plugin(&bed)).await;
    // From offset 3 of 7 bytes four are left, and the plugin writes five.
    let refused = session
        .read(&nobody(), "/a", 3, None, Box::new(MemorySink::new()))
        .await
        .expect_err("a byte too many");
    assert_eq!(refused.code(), Some(codes::PLUGIN_OUTPUT_TOO_LARGE));
}

#[tokio::test]
async fn a_read_with_a_gap_or_the_same_window_twice_fails() {
    let mut bed = FilesystemBed::new();
    let two = bed.data(b"ab");
    let gap = format!("{}\n{}", write_out(3, two), ok_unit());
    let (result, contents, _) = read_five(bed, gap).await;
    assert_eq!(what(&result.expect_err("a gap")), "read_order");
    assert!(contents.is_empty());

    let mut bed = FilesystemBed::new();
    let two = bed.data(b"ab");
    let twice = format!("{0}\n{0}\n{1}", write_out(0, two), ok_unit());
    let (result, contents, _) = read_five(bed, twice).await;
    assert_eq!(what(&result.expect_err("twice")), "read_order");
    assert_eq!(contents, b"ab");
}

#[tokio::test]
async fn a_write_larger_than_a_window_is_refused() {
    let bed = FilesystemBed::new().body(
        Export::Read,
        format!("{}\n{}", write_more_than_a_window(), ok_unit()),
    );
    let mut session = open(&plugin(&bed)).await;
    let refused = session
        .read(
            &nobody(),
            "/a",
            0,
            Some(8 * 1024 * 1024),
            Box::new(MemorySink::new()),
        )
        .await
        .expect_err("too much at once");
    assert_eq!(refused.code(), Some(codes::PLUGIN_WRITE_TOO_LARGE));
}

#[tokio::test]
async fn a_crash_in_the_middle_of_a_read_is_no_success() {
    let mut bed = FilesystemBed::new();
    let two = bed.data(b"ab");
    let (result, contents, closed) = read_five(bed, format!("{}\n{TRAP}", write_out(0, two))).await;
    let crashed = result.expect_err("crashed");
    assert_eq!(crashed.code(), Some(codes::PLUGIN_CRASHED));
    assert_eq!(contents, b"ab");
    assert!(closed);
}

#[tokio::test]
async fn a_free_space_no_disk_has_is_unknown() {
    let bed = FilesystemBed::new().body(Export::FreeSpace, free(Some(1 << 63)));
    let mut session = open(&plugin(&bed)).await;
    let free = session.free_space(&nobody(), "/").await.expect("asked");
    assert_eq!(free, None);
}

/// A caller that gives up leaves the instance half-way through a call.
#[tokio::test]
async fn a_dropped_call_closes_the_session() {
    let mut session = open(&plugin(&FilesystemBed::new().body(Export::List, SPIN))).await;
    let asker = nobody();
    let given_up =
        tokio::time::timeout(Duration::from_millis(100), session.list(&asker, "/", None)).await;
    assert!(given_up.is_err(), "the list never answers");
    assert!(session.is_closed());
}
