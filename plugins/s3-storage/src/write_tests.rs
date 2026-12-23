use super::*;
use crate::errors::exists;
use crate::test_support::{Conditions, Fake, Fault, SRC, error_body};

fn new(fake: &mut Fake, path: &str) -> Result<(), Failure> {
    write(
        &mut S3::default(),
        fake,
        path,
        Onto::Mode(WriteMode::CreateNew),
        SRC,
    )
}

fn over(fake: &mut Fake, path: &str) -> Result<(), Failure> {
    write(
        &mut S3::default(),
        fake,
        path,
        Onto::Mode(WriteMode::Truncate),
        SRC,
    )
}

fn source(data: &[u8]) -> Fake {
    let mut fake = Fake::new();
    fake.source = data.to_vec();
    fake
}

#[test]
fn parts_grow_so_that_ten_thousand_suffice() {
    assert_eq!(part_size(0), Some(PART));
    assert_eq!(part_size(MAX_PARTS * PART), Some(PART));
    assert_eq!(part_size(MAX_PARTS * PART + 1), Some(PART + MIB));
    let largest = MAX_PARTS * MAX_PART;
    assert_eq!(part_size(largest), Some(MAX_PART));
    assert_eq!(part_size(largest + 1), None);
    assert_eq!(part_size(u64::MAX), None);
}

#[test]
fn a_small_file_is_one_request() {
    let mut fake = source(b"hello");
    over(&mut fake, "/d/a").expect("written");
    assert_eq!(fake.data("d/a"), Some(&b"hello"[..]));
    assert_eq!(fake.requests, ["PUT /box/d/a"]);
    let mut fake = source(b"");
    over(&mut fake, "/a").expect("written");
    assert_eq!(fake.data("a"), Some(&b""[..]));
}

#[test]
fn a_new_file_replaces_nothing() {
    let mut fake = source(b"new").with("a", b"old").with("d/x", b"");
    assert_eq!(new(&mut fake, "/a"), Err(exists()));
    assert_eq!(new(&mut fake, "/d"), Err(exists()));
    assert_eq!(fake.count("PUT"), 0);
    new(&mut fake, "/b").expect("written");
    let sent = fake.headers.last().expect("a request");
    assert_eq!(*sent, [("If-None-Match".to_owned(), "*".to_owned())]);
    // Written by somebody else between the look and the writing.
    fake.meanwhile = Some(("PUT".into(), "box".into(), "c".into(), b"theirs".to_vec()));
    assert_eq!(new(&mut fake, "/c"), Err(exists()));
    assert_eq!(fake.data("c"), Some(&b"theirs"[..]));
}

#[test]
fn a_server_that_ignores_the_condition_is_covered_by_the_look() {
    let mut fake = source(b"new").with("a", b"old");
    fake.conditions = Conditions::Ignored;
    assert_eq!(new(&mut fake, "/a"), Err(exists()));
    assert_eq!(fake.data("a"), Some(&b"old"[..]));
}

#[test]
fn a_server_that_refuses_the_condition_gets_the_file_after_a_look() {
    let mut fake = source(b"new");
    fake.conditions = Conditions::Refused;
    new(&mut fake, "/a").expect("written");
    assert_eq!(fake.data("a"), Some(&b"new"[..]));
    assert_eq!(fake.count("PUT"), 2);

    // Neither the condition nor a look: nothing is written.
    fake.fail("HEAD", Fault::Answer(403, String::new()));
    let failure = new(&mut fake, "/b").expect_err("unsure");
    assert_eq!(failure.code(), Some(codes::CREATE_UNSURE));
    assert_eq!(fake.data("b"), None);
}

/// Written by somebody else as the server refuses the condition: seen by the look before the request
/// without it. A general `400` is about something else, and nothing follows it.
#[test]
fn a_new_file_goes_without_the_condition_only_after_another_look() {
    let mut fake = source(b"new");
    fake.conditions = Conditions::Refused;
    fake.meanwhile = Some(("PUT".into(), "box".into(), "a".into(), b"theirs".to_vec()));
    assert_eq!(new(&mut fake, "/a"), Err(exists()));
    assert_eq!(fake.data("a"), Some(&b"theirs"[..]));
    assert_eq!(fake.count("PUT"), 1);

    for code in ["InvalidArgument", "InvalidRequest"] {
        let mut fake = source(b"new");
        fake.fail("PUT", Fault::Answer(400, error_body(code)));
        let failure = new(&mut fake, "/a").expect_err("refused");
        assert_eq!(failure.code(), Some(codes::REFUSED));
        assert_eq!(fake.count("PUT"), 1, "{code}");
    }
}

#[test]
fn a_lost_answer_to_a_new_file_is_not_repeated() {
    let mut fake = source(b"new");
    fake.fail("PUT", Fault::LostAnswer);
    let failure = new(&mut fake, "/a").expect_err("unknown");
    assert_eq!(failure.code(), Some("plugin_http_failed"));
    assert_eq!(fake.count("PUT"), 1);
    // One that may be replaced is sent again.
    fake.fail("PUT", Fault::LostAnswer);
    over(&mut fake, "/a").expect("written");
    assert_eq!(fake.count("PUT"), 3);
}

#[test]
fn there_is_no_appending() {
    let mut fake = source(b"more").with("a", b"old");
    let failure = write(
        &mut S3::default(),
        &mut fake,
        "/a",
        Onto::Mode(WriteMode::Append),
        SRC,
    )
    .expect_err("whole files only");
    assert_eq!(failure.kind, FailureKind::NotSupported);
    assert!(fake.requests.is_empty());
}

#[test]
fn a_folder_is_a_marker() {
    let mut fake = Fake::new().with("a", b"");
    mkdir(&mut fake, "/d").expect("made");
    assert_eq!(fake.data("d/"), Some(&b""[..]));
    assert_eq!(mkdir(&mut fake, "/d"), Err(exists()));
    assert_eq!(mkdir(&mut fake, "/a"), Err(exists()));
    fake.fields.clear();
    let failure = mkdir(&mut fake, "/new-bucket").expect_err("no bucket");
    assert_eq!(failure.code(), Some(codes::NO_BUCKETS));
}

#[test]
fn a_refused_file_says_why() {
    let mut fake = source(b"x");
    fake.fail("PUT", Fault::Answer(403, error_body("AccessDenied")));
    let failure = over(&mut fake, "/a").expect_err("forbidden");
    assert_eq!(failure.code(), Some(codes::NO_PERMISSION));
}
