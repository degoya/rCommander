use super::*;
use crate::errors::codes;
use crate::test_support::{Fake, Fault, error_body};

#[test]
fn files_folders_and_the_root_are_told_apart() {
    let mut fake = Fake::new().with("d/a", b"123").with("made/", b"");
    let file = stat(&mut fake, "/d/a").expect("a file");
    assert_eq!(
        (file.name.as_str(), file.kind, file.size),
        ("a", EntryKind::File, Some(3))
    );
    assert_eq!(file.modified.as_deref(), Some("2009-10-12T17:50:30+00:00"));
    for (path, name) in [("/d", "d"), ("/made", "made"), ("/", "")] {
        assert_eq!(stat(&mut fake, path), Ok(folder(name.to_owned())), "{path}");
    }
    assert_eq!(
        stat(&mut fake, "/none"),
        Err(Failure::of(FailureKind::NotFound))
    );
    // `d` is no folder of `dd`.
    let mut fake = Fake::new().with("dd/a", b"");
    assert_eq!(
        stat(&mut fake, "/d"),
        Err(Failure::of(FailureKind::NotFound))
    );
}

#[test]
fn a_bucket_of_the_list_is_a_folder() {
    let mut fake = Fake::new();
    fake.fields.clear();
    assert_eq!(stat(&mut fake, "/"), Ok(folder(String::new())));
    assert!(fake.requests.is_empty());
    assert_eq!(stat(&mut fake, "/box"), Ok(folder("box".into())));
    let failure = stat(&mut fake, "/gone").expect_err("no bucket");
    assert_eq!(failure.code(), Some(codes::NO_BUCKET));
}

#[test]
fn a_forbidden_file_is_not_a_missing_one() {
    let mut fake = Fake::new();
    fake.fail("HEAD", Fault::Answer(403, String::new()));
    let failure = stat(&mut fake, "/a").expect_err("forbidden");
    assert_eq!(failure.code(), Some(codes::NO_PERMISSION));

    // The listing's answer has a body, and with it the reason.
    fake.fail("HEAD", Fault::Answer(403, String::new()));
    fake.fail("GET", Fault::Answer(403, error_body("InvalidAccessKeyId")));
    let failure = stat(&mut fake, "/a").expect_err("a wrong key");
    assert_eq!(failure.code(), Some(codes::WRONG_KEY));
}

#[test]
fn the_look_before_something_new() {
    let mut fake = Fake::new().with("a", b"").with("d/x", b"");
    assert_eq!(look(&mut fake, "/new"), Ok(Guard::Create { looked: true }));
    assert_eq!(look(&mut fake, "/a"), Err(exists()));
    assert_eq!(look(&mut fake, "/d"), Err(exists()));
    fake.fail("HEAD", Fault::Answer(403, String::new()));
    assert_eq!(look(&mut fake, "/b"), Ok(Guard::Create { looked: false }));
}

#[test]
fn a_file_is_removed_by_its_own_key() {
    let mut fake = Fake::new().with("a b", b"").with("a b/c", b"");
    remove_file(&mut fake, "/a b").expect("removed");
    assert_eq!(fake.requests, ["DELETE /box/a%20b"]);
    assert!(fake.object("a b/c").is_some());
    fake.fail("DELETE", Fault::Answer(403, error_body("AccessDenied")));
    let failure = remove_file(&mut fake, "/a b").expect_err("forbidden");
    assert_eq!(failure.code(), Some(codes::NO_PERMISSION));
}

#[test]
fn a_removal_whose_answer_is_lost_is_done() {
    let mut fake = Fake::new().with("a", b"");
    fake.fail("DELETE", Fault::LostAnswer);
    fake.fail("DELETE", Fault::Answer(404, error_body("NoSuchKey")));
    remove_file(&mut fake, "/a").expect("removed");
    // Without a lost answer it is not found.
    fake.fail("DELETE", Fault::Answer(404, error_body("NoSuchKey")));
    let failure = remove_file(&mut fake, "/a").expect_err("not there");
    assert_eq!(failure.kind, FailureKind::NotFound);
}

#[test]
fn only_an_empty_folder_is_removed() {
    let mut fake = Fake::new().with("d/", b"").with("d/a", b"").with("e/", b"");
    let failure = remove_dir(&mut fake, "/d").expect_err("not empty");
    assert_eq!(failure.code(), Some(codes::NOT_EMPTY));
    assert_eq!(fake.count("DELETE"), 0);
    remove_dir(&mut fake, "/e").expect("only its marker");
    assert!(fake.object("e/").is_none());
    remove_file(&mut fake, "/d/a").expect("removed");
    remove_dir(&mut fake, "/d").expect("empty now");
    // One that lived from its files alone is gone with them.
    remove_dir(&mut fake, "/f").expect("nothing to remove");
    assert_eq!(fake.count("DELETE"), 3);
}

#[test]
fn a_marker_with_contents_is_not_thrown_away() {
    let mut fake = Fake::new().with("d/", b"notes");
    let failure = remove_dir(&mut fake, "/d").expect_err("not empty");
    assert_eq!(failure.code(), Some(codes::NOT_EMPTY));
    assert!(fake.object("d/").is_some());
}

#[test]
fn a_bucket_is_not_removed() {
    let mut fake = Fake::new();
    let failure = remove_dir(&mut fake, "/").expect_err("the bucket");
    assert_eq!(failure.code(), Some(codes::NO_BUCKETS));
    assert!(fake.requests.is_empty());
}
