use super::*;
use crate::errors::codes;
use crate::test_support::{Fake, Fault, OUT, error_body};

fn part(
    versions: &mut Versions,
    fake: &mut Fake,
    offset: u64,
    length: Option<u64>,
) -> Result<Vec<u8>, Failure> {
    fake.sink.clear();
    read(versions, fake, "/a", (offset, length), OUT)?;
    Ok(std::mem::take(&mut fake.sink))
}

#[test]
fn a_file_is_read_whole_and_from_any_position() {
    let mut fake = Fake::new().with("a", b"0123456789");
    let mut versions = Versions::new();
    let cases: [(u64, Option<u64>, &[u8]); 6] = [
        (0, None, b"0123456789"),
        (3, None, b"3456789"),
        (3, Some(4), b"3456"),
        (8, Some(100), b"89"),
        (10, None, b""),
        (99, Some(1), b""),
    ];
    for (offset, length, wanted) in cases {
        let read = part(&mut versions, &mut fake, offset, length).expect("a part");
        assert_eq!(read, wanted, "{offset} {length:?}");
    }
}

#[test]
fn a_reading_in_parts_asks_for_the_size_once() {
    let mut fake = Fake::new().with("a", b"0123456789");
    let mut versions = Versions::new();
    let mut whole = Vec::new();
    for offset in [0, 4, 8] {
        whole.extend(part(&mut versions, &mut fake, offset, Some(4)).expect("a part"));
    }
    assert_eq!(whole, b"0123456789");
    assert_eq!(fake.count("HEAD"), 1);
    let last = fake.headers.last().expect("a request");
    assert!(
        last.contains(&("Range".into(), "bytes=8-9".into())),
        "{last:?}"
    );
    assert!(
        last.contains(&("If-Match".into(), "\"v1\"".into())),
        "{last:?}"
    );
}

#[test]
fn a_file_replaced_in_between_ends_the_reading() {
    let mut fake = Fake::new().with("a", b"old old old");
    let mut versions = Versions::new();
    part(&mut versions, &mut fake, 0, Some(4)).expect("a part");
    fake.put("box", "a", b"new new new");
    assert_eq!(part(&mut versions, &mut fake, 4, Some(4)), Err(changed()));
    assert!(fake.sink.is_empty());
    let whole = part(&mut versions, &mut fake, 0, None).expect("a new reading");
    assert_eq!(whole, b"new new new");
}

#[test]
fn a_failed_part_goes_on_with_the_same_version() {
    let mut fake = Fake::new().with("a", b"old old old");
    let mut versions = Versions::new();
    part(&mut versions, &mut fake, 0, Some(4)).expect("a part");
    fake.fail("GET", Fault::Lost);
    let failure = part(&mut versions, &mut fake, 4, Some(4)).expect_err("broken");
    assert_eq!(failure.code(), Some("plugin_http_failed"), "the host's own");
    fake.put("box", "a", b"new new new");
    assert_eq!(part(&mut versions, &mut fake, 4, Some(4)), Err(changed()));
}

#[test]
fn a_server_that_does_not_know_if_match_is_checked_by_the_etag_it_sends() {
    let mut fake = Fake::new().with("a", b"0123456789");
    let mut versions = Versions::new();
    fake.fail("GET", Fault::Answer(501, error_body("NotImplemented")));
    let read = part(&mut versions, &mut fake, 0, Some(2)).expect("without the condition");
    assert_eq!(read, b"01");
    fake.put("box", "a", b"9876543210");
    fake.fail("GET", Fault::Answer(501, error_body("NotImplemented")));
    assert_eq!(part(&mut versions, &mut fake, 2, Some(2)), Err(changed()));
}

#[test]
fn a_busy_server_is_asked_again_and_a_stop_is_heard() {
    let mut fake = Fake::new().with("a", b"0123");
    fake.fail("GET", Fault::Answer(503, error_body("SlowDown")));
    let mut versions = Versions::new();
    let read = part(&mut versions, &mut fake, 0, None).expect("the second try");
    assert_eq!(read, b"0123");
    fake.stop_after = Some(fake.requests.len());
    let failure = part(&mut versions, &mut fake, 1, None).expect_err("stopped");
    assert_eq!(failure.kind, FailureKind::Cancelled);
}

#[test]
fn an_archived_file_says_so() {
    let mut fake = Fake::new().with("a", b"0123");
    fake.fail("GET", Fault::Answer(403, error_body("InvalidObjectState")));
    let failure = part(&mut Versions::new(), &mut fake, 0, None).expect_err("archived");
    assert_eq!(failure.code(), Some(codes::ARCHIVED));
}

#[test]
fn an_answer_with_other_bytes_is_refused() {
    let mut fake = Fake::new().with("a", b"0123456789");
    // `200` with the start of the file to a request for a later part of it.
    fake.fail("GET", Fault::Answer(200, "0123".into()));
    let read = part(&mut Versions::new(), &mut fake, 4, Some(4));
    assert_eq!(read, Err(bad_answer()));
}

#[test]
fn an_answer_that_ends_early_is_not_the_end_of_the_file() {
    let mut fake = Fake::new().with("a", b"0123456789");
    // `200` and no length, as from a connection that closed.
    fake.fail("GET", Fault::Answer(200, "0123".into()));
    let read = part(&mut Versions::new(), &mut fake, 0, None);
    assert_eq!(read, Err(cut_short()));
    // The object holds less than it says.
    if let Some(stored) = fake.buckets.get_mut("box").and_then(|all| all.get_mut("a")) {
        stored.data.truncate(6);
    }
    let read = part(&mut Versions::new(), &mut fake, 4, Some(4));
    assert_eq!(read, Err(cut_short()));
}

#[test]
fn a_folder_is_not_read() {
    let mut fake = Fake::new().with("a/b", b"");
    let failure = part(&mut Versions::new(), &mut fake, 0, None).expect_err("a folder");
    assert_eq!(failure, Failure::of(FailureKind::NotFound));
}

#[test]
fn only_so_many_readings_are_remembered() {
    let mut fake = Fake::new().with("a", b"0123");
    let mut versions = Versions::new();
    for _ in 0..MAX_VERSIONS + 5 {
        part(&mut versions, &mut fake, 0, Some(1)).expect("a part");
    }
    assert_eq!(versions.len(), MAX_VERSIONS);
    forget(&mut versions, "/a");
    assert!(versions.is_empty());
}
