use super::*;
use crate::test_support::Fake;

fn at(bucket: &str, key: &str) -> Place {
    Place {
        bucket: bucket.to_owned(),
        key: key.to_owned(),
    }
}

#[test]
fn with_a_bucket_in_the_form_the_tree_is_its_contents() {
    let mut fake = Fake::new();
    assert_eq!(place(&mut fake, "/"), Ok(Some(at("box", ""))));
    assert_eq!(place(&mut fake, "/a/b"), Ok(Some(at("box", "a/b"))));
}

#[test]
fn without_one_the_first_name_is_the_bucket() {
    let mut fake = Fake::new();
    fake.fields.insert("bucket".into(), "  ".into());
    assert_eq!(place(&mut fake, "/"), Ok(None));
    assert_eq!(place(&mut fake, "/one"), Ok(Some(at("one", ""))));
    assert_eq!(place(&mut fake, "/one/a/b"), Ok(Some(at("one", "a/b"))));
    for path in ["/", "/one"] {
        let failure = inside(&mut fake, path).expect_err("no file");
        assert_eq!(failure.code(), Some(codes::NO_BUCKETS), "{path}");
    }
}

#[test]
fn a_path_that_is_none_reaches_no_server() {
    let mut fake = Fake::new();
    for path in ["", "a", "/a//b", "/a/", "/./a", "/a/..", "/a\nb", "/a\\b"] {
        let failure = place(&mut fake, path).expect_err(path);
        assert_eq!(failure.code(), Some(codes::BAD_NAME), "{path}");
    }
    let long = format!("/{}", "a".repeat(MAX_KEY + 1));
    let failure = place(&mut fake, &long).expect_err("too long");
    assert_eq!(failure.code(), Some(codes::KEY_TOO_LONG));
    for bucket in ["a/b", "..", "a?b", "a%2Fb", "b\u{fc}cket"] {
        fake.fields.insert("bucket".into(), bucket.into());
        let failure = place(&mut fake, "/x").expect_err(bucket);
        assert_eq!(failure.code(), Some(codes::BAD_BUCKET), "{bucket}");
    }
    assert!(fake.requests.is_empty());
}

#[test]
fn addresses_encode_every_reserved_byte_once() {
    let place = at("box", "a b/c+d?e#f%20/\u{e4}~");
    assert_eq!(place.url(), "/box/a%20b/c%2Bd%3Fe%23f%2520/%C3%A4~");
    assert_eq!(place.marker_url(), format!("{}/", place.url()));
    assert_eq!(place.name(), "\u{e4}~");
    assert_eq!(encode_value("a/b=&"), "a%2Fb%3D%26");
}

#[test]
fn listed_keys_decode_back() {
    assert_eq!(decode("a+b%2Bc%2F%C3%A4").as_deref(), Some("a b+c/\u{e4}"));
    for broken in ["%", "%2", "%zz", "%FF", "%+1"] {
        assert_eq!(decode(broken), None, "{broken}");
    }
}

#[test]
fn what_is_sent_back_to_the_server_is_one_short_line() {
    assert_eq!(opaque("a+/=\"", 5).as_deref(), Ok("a+/=\""));
    for text in ["", "a\r\nX: y", "\u{e4}", "123456"] {
        assert_eq!(opaque(text, 5), Err(bad_answer()), "{text:?}");
    }
}
