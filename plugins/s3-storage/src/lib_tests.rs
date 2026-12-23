use super::*;
use crate::test_support::{Fake, Fault, OUT, SRC, error_body};

/// Every call as rCommander makes it, in the order a person would.
#[test]
fn a_tree_is_made_filled_changed_and_removed() {
    let mut fake = Fake::new();
    fake.source = b"hello".to_vec();
    let mut s3 = S3::default();
    {
        let host: &mut dyn Host = &mut fake;
        s3.mkdir(host, "/d").expect("made");
        s3.write(host, "/d/a", WriteMode::CreateNew, SRC)
            .expect("written");
        let listing = s3.list(host, "/d", None).expect("listed");
        assert_eq!(listing.entries.len(), 1);
        assert_eq!(s3.stat(host, "/d/a"), Ok(listing.entries[0].clone()));
        s3.read(host, "/d/a", 1, Some(3), OUT).expect("read");
    }
    assert_eq!(fake.sink, b"ell");
    let host: &mut dyn Host = &mut fake;
    s3.rename(host, "/d/a", "/d/b", false).expect("renamed");
    s3.remove_file(host, "/d/b").expect("removed");
    s3.remove_dir(host, "/d").expect("removed");
    let listing = s3.list(host, "/", None).expect("listed");
    assert_eq!(listing, Listing::default());
}

/// rCommander makes one last call before it lets a store go: `stat` of the root.
#[test]
fn an_abort_that_failed_is_tried_again_by_a_look() {
    let mut fake = Fake::new();
    let mut s3 = S3::default();
    fake.source = vec![7; 17 * 1024 * 1024];
    let denied = Fault::Answer(403, error_body("AccessDenied"));
    fake.fail("partNumber=1", denied);
    for _ in 0..3 {
        fake.fail("DELETE", Fault::Lost);
    }
    s3.write(&mut fake, "/a", WriteMode::Truncate, SRC)
        .expect_err("forbidden");
    assert_eq!(fake.uploads.len(), 1);
    s3.stat(&mut fake, "/").expect("a look");
    assert!(fake.uploads.is_empty());
    assert!(fake.logged.is_empty());
}

/// No request names a key, a signature, a date or a server: all four are the host's.
#[test]
fn a_request_is_relative_and_unsigned() {
    let mut fake = Fake::new().with("a", b"data");
    let mut s3 = S3::default();
    let host: &mut dyn Host = &mut fake;
    s3.list(host, "/", None).expect("listed");
    s3.read(host, "/a", 0, None, OUT).expect("read");
    s3.rename(host, "/a", "/b", false).expect("renamed");
    for line in &fake.requests {
        let url = line.split(' ').nth(1).expect("an address");
        assert!(url.starts_with("/box"), "{line}");
        assert!(!line.to_ascii_lowercase().contains("x-amz-"), "{line}");
    }
    for (name, _) in fake.headers.iter().flatten() {
        let name = name.to_ascii_lowercase();
        let hosts = ["authorization", "date", "host", "x-amz-date"];
        assert!(!hosts.contains(&name.as_str()), "{name}");
        assert!(!name.starts_with("x-amz-content") && !name.starts_with("x-amz-security"));
    }
}
