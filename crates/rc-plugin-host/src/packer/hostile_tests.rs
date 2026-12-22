//! *A hostile packer* (RC-120-40): one that announces millions of entries, never ends its
//! listing, crashes in the middle of an entry, lies about a size or asks for what it was not
//! given changes nothing outside its own answer - no entry is put in place half-written, and the
//! caller is told which ones are not there.

use std::time::{Duration, Instant};

use super::tests::{MAX_ENTRIES, Recorder, open, plugin};
use crate::{
    failure::codes,
    testbed::{
        SPIN, TRAP, ok_pair,
        packer::{
            BedEntry, Export, FINISH, HANDLE_RET, PackerBed, extract_each, list_forever, ok_info,
            open_asked, write_entry,
        },
    },
};

/// An archive of one file `a.txt` stating `size` bytes, whose `extract` is `body`; `hello` is
/// placed for the body to write.
fn one_file(size: u64, body: impl FnOnce((u32, u32)) -> String) -> PackerBed {
    let mut bed = PackerBed::new();
    let hello = bed.data(b"hello");
    bed.archive(&[BedEntry::file("", "a.txt", size)], b"")
        .body(Export::Extract, body(hello))
}

/// Opens the bed's archive, lists it and extracts entry 0; answers the call's result and what
/// the caller's sinks saw.
async fn extract_first(
    bed: &PackerBed,
) -> (
    Result<Vec<(u64, rc_plugin_types::Failure)>, rc_plugin_types::Failure>,
    Recorder,
    bool,
) {
    let plugin = plugin(bed);
    let mut session = open(&plugin).await.expect("opened");
    session.list().await.expect("listed");
    let recorder = Recorder::default();
    let result = session.extract(&[0], recorder.boxed()).await;
    (result, recorder, session.is_closed())
}

fn only_failure(
    result: Result<Vec<(u64, rc_plugin_types::Failure)>, rc_plugin_types::Failure>,
) -> String {
    let failed = result.expect("the call itself succeeded");
    assert_eq!(failed.len(), 1, "{failed:?}");
    assert_eq!(failed[0].0, 0);
    failed[0].1.code().unwrap_or_default().to_owned()
}

#[tokio::test]
async fn an_archive_announcing_ten_million_entries_is_refused_at_open() {
    let bed = PackerBed::new().body(Export::Open, ok_info(Some(10_000_000), false, false));
    let refused = open(&plugin(&bed)).await.err().expect("refused");
    assert_eq!(refused.code(), Some(codes::PLUGIN_ARCHIVE_TOO_LARGE));
}

#[tokio::test]
async fn a_batch_over_the_cap_is_refused_and_closes_the_session() {
    let mut bed = PackerBed::new();
    let name = bed.data(b"x");
    let bed = bed.body(Export::List, list_forever(4097, name));
    let mut session = open(&plugin(&bed)).await.expect("opened");
    let refused = session.list().await.expect_err("too many at once");
    assert_eq!(refused.code(), Some(codes::PLUGIN_BAD_OUTPUT));
    assert_eq!(
        refused.params.get("what").map(String::as_str),
        Some("list_batch")
    );
    assert!(session.is_closed());
    let after = session.list().await.expect_err("closed");
    assert_eq!(after.code(), Some(codes::PLUGIN_SESSION_CLOSED));
}

#[tokio::test]
async fn a_listing_that_never_ends_stops_at_the_entry_limit() {
    let mut bed = PackerBed::new();
    let name = bed.data(b"x");
    let bed = bed.body(Export::List, list_forever(4096, name));
    let mut session = open(&plugin(&bed)).await.expect("opened");
    let mut batches = 0_u64;
    let refused = loop {
        match session.list().await {
            Ok(batch) => {
                assert_eq!(batch.len(), 4096);
                batches += 1;
                assert!(batches * 4096 <= MAX_ENTRIES, "the listing went on");
            }
            Err(refused) => break refused,
        }
    };
    assert_eq!(refused.code(), Some(codes::PLUGIN_ARCHIVE_TOO_LARGE));
    assert_eq!(batches, MAX_ENTRIES / 4096);
    assert!(session.is_closed());
}

#[tokio::test]
async fn a_crash_in_the_middle_of_an_entry_leaves_nothing_in_place() {
    let bed = one_file(5, |hello| {
        extract_each(&format!("{}\n{TRAP}", write_entry(0, hello)))
    });
    let (result, recorder, closed) = extract_first(&bed).await;
    let crashed = result.expect_err("crashed");
    assert_eq!(crashed.code(), Some(codes::PLUGIN_CRASHED));
    assert!(recorder.finished().is_empty());
    assert_eq!(recorder.discarded(), vec![0]);
    assert!(closed);
}

#[tokio::test]
async fn an_entry_shorter_than_its_listing_is_not_put_in_place() {
    let bed = one_file(9, |hello| {
        extract_each(&format!("{}\n{FINISH}", write_entry(0, hello)))
    });
    let (result, recorder, closed) = extract_first(&bed).await;
    assert_eq!(only_failure(result), codes::PLUGIN_ENTRY_LENGTH);
    assert!(recorder.finished().is_empty());
    assert_eq!(recorder.discarded(), vec![0]);
    assert!(!closed, "the archive stays readable");
}

#[tokio::test]
async fn an_entry_longer_than_its_listing_is_cut_off_and_not_put_in_place() {
    let bed = one_file(3, |hello| {
        extract_each(&format!("{}\n{FINISH}", write_entry(0, hello)))
    });
    let (result, recorder, _) = extract_first(&bed).await;
    assert_eq!(only_failure(result), codes::PLUGIN_OUTPUT_TOO_LARGE);
    assert!(recorder.finished().is_empty());
    assert_eq!(recorder.discarded(), vec![0]);
    assert_eq!(recorder.contents(0), Some(Vec::new()));
}

#[tokio::test]
async fn an_entry_written_past_its_end_at_an_offset_is_refused() {
    // Five bytes at offset 1 of an entry of five: the sum is over the listed size.
    let bed = one_file(5, |hello| {
        extract_each(&format!("{}\n{FINISH}", write_entry(1, hello)))
    });
    let (result, recorder, _) = extract_first(&bed).await;
    assert_eq!(only_failure(result), codes::PLUGIN_OUTPUT_TOO_LARGE);
    assert!(recorder.finished().is_empty());
}

#[tokio::test]
async fn an_entry_never_finished_is_discarded_when_the_call_ends() {
    let bed = one_file(5, |hello| extract_each(&write_entry(0, hello)));
    let (result, recorder, closed) = extract_first(&bed).await;
    assert_eq!(only_failure(result), codes::PLUGIN_ENTRY_UNFINISHED);
    assert!(recorder.finished().is_empty());
    assert_eq!(recorder.discarded(), vec![0]);
    assert!(!closed);
}

#[tokio::test]
async fn a_sink_asked_for_twice_discards_the_first() {
    let bed = one_file(5, |_| {
        format!(
            "(local.set $i (i32.const 0))\n{}\n{}\n{}",
            open_asked(0),
            open_asked(0),
            ok_pair((0, 0))
        )
    });
    let (result, recorder, _) = extract_first(&bed).await;
    assert_eq!(only_failure(result), codes::PLUGIN_ENTRY_TWICE);
    assert!(recorder.finished().is_empty());
    assert_eq!(recorder.discarded(), vec![0]);
}

#[tokio::test]
async fn an_entry_the_call_did_not_want_gets_no_sink() {
    // The plugin asks for index 1 where 0 was wanted; a trap if the host handed one out.
    let bed = one_file(5, |_| {
        format!(
            "(local.set $i (i32.const 0))\n{}\n\
             (if (i32.eqz (i32.load8_u (i32.const {HANDLE_RET}))) (then unreachable))\n{}",
            open_asked(1),
            ok_pair((0, 0))
        )
    });
    let (result, recorder, _) = extract_first(&bed).await;
    assert_eq!(only_failure(result), codes::PLUGIN_ENTRY_UNFINISHED);
    assert!(recorder.seen.lock().expect("the record").opened.is_empty());
}

#[tokio::test]
async fn no_sink_outside_an_extract() {
    // `list` asks for an entry's sink; a trap if the host handed one out.
    let bed = PackerBed::new().body(
        Export::List,
        format!(
            "(call $open_entry (i64.const 0) (i32.const {HANDLE_RET}))\n\
             (if (i32.eqz (i32.load8_u (i32.const {HANDLE_RET}))) (then unreachable))\n{}",
            ok_pair((0, 0))
        ),
    );
    let mut session = open(&plugin(&bed)).await.expect("opened");
    assert!(session.list().await.expect("listed").is_empty());
}

#[tokio::test]
async fn an_extract_that_moves_no_byte_ends_at_the_idle_deadline() {
    let bed = one_file(5, |_| SPIN.to_owned());
    let started = Instant::now();
    let (result, recorder, closed) = extract_first(&bed).await;
    let stopped = result.expect_err("stopped");
    assert!(
        matches!(
            stopped.code(),
            Some(codes::PLUGIN_TIMED_OUT | codes::PLUGIN_OUT_OF_FUEL)
        ),
        "{stopped:?}"
    );
    assert!(started.elapsed() < Duration::from_secs(20));
    assert!(recorder.finished().is_empty());
    assert!(closed);
}

#[tokio::test]
async fn a_list_that_never_answers_ends_at_its_deadline_and_closes_the_session() {
    let bed = PackerBed::new().body(Export::List, SPIN);
    let mut session = open(&plugin(&bed)).await.expect("opened");
    let started = Instant::now();
    let refused = session.list().await.expect_err("never answered");
    assert!(matches!(
        refused.code(),
        Some(codes::PLUGIN_TIMED_OUT | codes::PLUGIN_OUT_OF_FUEL)
    ));
    assert!(started.elapsed() < Duration::from_secs(20));
    assert!(session.is_closed());
}
