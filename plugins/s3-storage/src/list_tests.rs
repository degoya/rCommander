use super::*;
use crate::errors::codes;
use crate::test_support::{Fake, Fault, element, error_body};

fn names(listing: &Listing) -> Vec<(&str, EntryKind)> {
    let entries = listing.entries.iter();
    entries
        .filter(|entry| !entry.name.is_empty())
        .map(|entry| (entry.name.as_str(), entry.kind))
        .collect()
}

/// The keys rCommander is told of and not shown.
fn nameless_of(listing: &Listing) -> usize {
    let entries = listing.entries.iter();
    entries.filter(|entry| entry.name.is_empty()).count()
}

#[test]
fn a_folder_is_listed_page_by_page() {
    let mut fake = Fake::new()
        .with("d/", b"")
        .with("d/a b+c.txt", b"123")
        .with("d/sub/x", b"")
        .with("d/sub/y", b"")
        .with("d/z", b"")
        .with("other", b"");
    fake.page = Some(2);
    let mut found = Vec::new();
    let mut cursor = None;
    loop {
        let page = list(&mut fake, "/d", cursor.as_deref()).expect("a page");
        found.extend(page.entries);
        cursor = page.next;
        if cursor.is_none() {
            break;
        }
    }
    let shown: Vec<_> = found
        .iter()
        .map(|entry| (entry.name.as_str(), entry.kind, entry.size))
        .collect();
    assert_eq!(
        shown,
        [
            ("a b+c.txt", EntryKind::File, Some(3)),
            // One page: its files, then its folders.
            ("z", EntryKind::File, Some(0)),
            ("sub", EntryKind::Folder, None),
        ]
    );
    assert_eq!(
        found[0].modified.as_deref(),
        Some("2009-10-12T17:50:30+00:00")
    );
    assert_eq!(fake.count("GET /box?list-type=2&"), 2);
    assert!(fake.logged.is_empty(), "the marker is nothing to report");
}

#[test]
fn keys_that_are_no_path_are_counted_not_renamed() {
    let mut fake = Fake::new()
        .with("a", b"")
        .with("/lead", b"")
        .with("..", b"")
        .with("../up", b"")
        .with("line\nbreak", b"")
        .with("back\\slash", b"");
    let listing = list(&mut fake, "/", None).expect("the bucket");
    assert_eq!(names(&listing), [("a", EntryKind::File)]);
    assert_eq!(nameless_of(&listing), 5, "rCommander counts them");
    assert_eq!(fake.logged.len(), 1);
    assert!(fake.logged[0].starts_with("warn: 5 "), "{:?}", fake.logged);
    assert!(!fake.logged[0].contains("slash"));
}

#[test]
fn a_file_comes_before_a_folder_of_its_name() {
    let mut fake = Fake::new().with("a", b"1").with("a/b", b"2");
    let listing = list(&mut fake, "/", None).expect("the bucket");
    assert_eq!(
        names(&listing),
        [("a", EntryKind::File), ("a", EntryKind::Folder)]
    );
}

#[test]
fn an_empty_bucket_is_empty_and_a_missing_folder_not_found() {
    let mut fake = Fake::new().with("made/", b"");
    assert_eq!(list(&mut fake, "/made", None), Ok(Listing::default()));
    let failure = list(&mut fake, "/none", None).expect_err("not there");
    assert_eq!(failure, Failure::of(FailureKind::NotFound));
    let mut fake = Fake::new();
    assert_eq!(list(&mut fake, "/", None), Ok(Listing::default()));
}

#[test]
fn without_a_bucket_the_buckets_are_the_folders() {
    let mut fake = Fake::new();
    fake.fields.clear();
    fake.put("two", "x", b"");
    fake.page = Some(1);
    let first = list(&mut fake, "/", None).expect("a page");
    assert_eq!(names(&first), [("box", EntryKind::Folder)]);
    assert_eq!(
        first.entries[0].modified.as_deref(),
        Some("2020-01-02T03:04:05+00:00")
    );
    let second = list(&mut fake, "/", first.next.as_deref()).expect("a page");
    assert_eq!(names(&second), [("two", EntryKind::Folder)]);
    assert_eq!(second.next, None);
    let inside = list(&mut fake, "/two", None).expect("a bucket");
    assert_eq!(names(&inside), [("x", EntryKind::File)]);
}

#[test]
fn a_token_that_repeats_itself_ends_the_listing() {
    let mut fake = Fake::new();
    let same = element(
        "ListBucketResult",
        "<IsTruncated>true</IsTruncated><NextContinuationToken>t</NextContinuationToken>",
    );
    fake.fail("GET", Fault::Answer(200, same));
    assert_eq!(list(&mut fake, "/", Some("t")), Err(bad_answer()));
}

#[test]
fn a_foreign_key_makes_the_answer_a_wrong_one() {
    for foreign in [
        "<Contents><Key>else/where</Key></Contents><Contents><Key>d/ok</Key></Contents>",
        "<Contents><Key>d/ok</Key></Contents><CommonPrefixes><Prefix>else/</Prefix></CommonPrefixes>",
    ] {
        let mut fake = Fake::new();
        let answer = element("ListBucketResult", foreign);
        fake.fail("GET", Fault::Answer(200, answer));
        assert_eq!(list(&mut fake, "/d", None), Err(bad_answer()), "{foreign}");
    }
}

#[test]
fn a_refused_listing_says_why() {
    let mut fake = Fake::new();
    fake.fail(
        "GET",
        Fault::Answer(403, error_body("RequestTimeTooSkewed")),
    );
    let failure = list(&mut fake, "/", None).expect_err("refused");
    assert_eq!(failure.code(), Some(codes::CLOCK));
    fake.fields.insert("bucket".into(), "gone".into());
    let failure = list(&mut fake, "/", None).expect_err("no bucket");
    assert_eq!(failure.code(), Some(codes::NO_BUCKET));
}
