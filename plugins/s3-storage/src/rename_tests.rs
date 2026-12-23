use super::*;
use crate::test_support::{Fake, Fault, element, error_body};

fn moved(fake: &mut Fake, replace: bool) -> Result<(), Failure> {
    let onto = if replace { Onto::Any } else { Onto::Free };
    rename(&mut Versions::new(), fake, "/a b", "/d/new", onto)
}

/// The headers of the copy.
fn copy_headers(fake: &Fake) -> Headers {
    let copy = fake
        .requests
        .iter()
        .position(|line| line == "PUT /box/d/new")
        .expect("a copy");
    fake.headers[copy].clone()
}

#[test]
fn a_file_is_copied_then_removed() {
    let mut fake = Fake::new().with("a b", b"data");
    moved(&mut fake, false).expect("renamed");
    assert_eq!(fake.data("d/new"), Some(&b"data"[..]));
    assert!(fake.object("a b").is_none());
    let sent = copy_headers(&fake);
    for (name, value) in [
        ("x-amz-copy-source", "/box/a%20b"),
        ("x-amz-copy-source-if-match", "\"v1\""),
        ("If-None-Match", "*"),
    ] {
        assert!(
            sent.contains(&(name.into(), value.into())),
            "{name}: {sent:?}"
        );
    }
    assert_eq!(
        fake.requests.last().map(String::as_str),
        Some("DELETE /box/a%20b")
    );
}

#[test]
fn a_target_is_replaced_only_when_asked() {
    let mut fake = Fake::new().with("a b", b"data").with("d/new", b"old");
    assert_eq!(moved(&mut fake, false), Err(exists()));
    assert_eq!(fake.data("d/new"), Some(&b"old"[..]));
    // One that appears after the look.
    let mut fake = Fake::new().with("a b", b"data");
    fake.meanwhile = Some(("PUT".into(), "box".into(), "d/new".into(), b"old".to_vec()));
    assert_eq!(moved(&mut fake, false), Err(exists()));
    assert_eq!(fake.data("a b"), Some(&b"data"[..]));
    moved(&mut fake, true).expect("replaced");
    assert_eq!(fake.data("d/new"), Some(&b"data"[..]));
}

#[test]
fn nothing_is_removed_before_the_copy_is_confirmed() {
    for body in [
        error_body("InternalError"),
        error_body("AccessDenied"),
        element("Other", ""),
        String::new(),
    ] {
        let mut fake = Fake::new().with("a b", b"data");
        fake.fail("PUT", Fault::Answer(200, body));
        moved(&mut fake, false).expect_err("not confirmed");
        assert_eq!(fake.count("DELETE"), 0);
        assert!(fake.object("a b").is_some());
    }
}

#[test]
fn an_original_changed_meanwhile_stays() {
    // Before the copy.
    let mut fake = Fake::new().with("a b", b"data");
    fake.meanwhile = Some(("PUT".into(), "box".into(), "a b".into(), b"newer".to_vec()));
    assert_eq!(moved(&mut fake, false), Err(changed()));
    assert!(fake.object("d/new").is_none());
    // Between the copy and the removal: the look, the copy, the second look.
    let mut fake = Fake::new().with("a b", b"data");
    fake.meanwhile = Some((
        "#3 HEAD".into(),
        "box".into(),
        "a b".into(),
        b"newer".to_vec(),
    ));
    let failure = moved(&mut fake, true).expect_err("half done");
    assert_eq!(failure.code(), Some(codes::SOURCE_LEFT));
    assert_eq!(fake.data("a b"), Some(&b"newer"[..]));
}

#[test]
fn an_original_that_cannot_be_removed_is_told() {
    let mut fake = Fake::new().with("a b", b"data");
    fake.fail("DELETE", Fault::Answer(403, error_body("AccessDenied")));
    let failure = moved(&mut fake, false).expect_err("half done");
    assert_eq!(failure.code(), Some(codes::SOURCE_LEFT));
    assert!(fake.object("d/new").is_some() && fake.object("a b").is_some());
}

#[test]
fn a_folder_is_not_renamed_and_a_missing_file_not_found() {
    let mut fake = Fake::new().with("a b/x", b"");
    let failure = moved(&mut fake, false).expect_err("a folder");
    assert_eq!(failure.code(), Some(codes::RENAME_FOLDER));
    let failure = moved(&mut Fake::new(), false).expect_err("nothing");
    assert_eq!(failure, Failure::of(FailureKind::NotFound));
}

#[test]
fn the_same_name_changes_nothing() {
    let mut fake = Fake::new().with("a", b"data");
    rename(&mut Versions::new(), &mut fake, "/a", "/a", Onto::Any).expect("nothing to do");
    assert_eq!(fake.requests, ["HEAD /box/a"]);
}

#[test]
fn a_copy_keeps_its_class_and_a_huge_file_is_refused() {
    let mut fake = Fake::new().with("a b", b"data");
    let class: (String, String) = ("x-amz-storage-class".into(), "STANDARD_IA".into());
    let stored = |fake: &mut Fake, size: u64| {
        let all = fake.buckets.get_mut("box").expect("the bucket");
        let stored = all.get_mut("a b").expect("the object");
        stored.size = size;
        stored.headers = vec![("x-amz-storage-class".into(), "STANDARD_IA".into())];
    };
    stored(&mut fake, MAX_COPY + 1);
    let failure = moved(&mut fake, true).expect_err("too large");
    assert_eq!(failure.code(), Some(codes::COPY_TOO_LARGE));
    assert_eq!(fake.count("PUT"), 0);
    stored(&mut fake, MAX_COPY);
    moved(&mut fake, true).expect("renamed");
    assert!(copy_headers(&fake).contains(&class));
}
