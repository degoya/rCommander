use super::*;
use crate::errors::{HTTP_FAILED, exists};
use crate::test_support::{Conditions, Fake, Fault, SRC, error_body};
use crate::types::WriteMode;
use crate::write::{MIB, Onto, PART, write};

/// A source of two whole parts and a rest, each block telling its place.
fn large() -> Fake {
    let mut fake = Fake::new();
    let blocks = (2 * PART + MIB) / 4096;
    for block in 0..blocks {
        let mut bytes = [0_u8; 4096];
        bytes[..8].copy_from_slice(&block.to_le_bytes());
        fake.source.extend_from_slice(&bytes);
    }
    fake
}

fn send(s3: &mut S3, fake: &mut Fake, mode: WriteMode) -> Result<(), Failure> {
    write(s3, fake, "/a", Onto::Mode(mode), SRC)
}

/// The failure of writing the file anew.
fn failed(fake: &mut Fake) -> Failure {
    send(&mut S3::default(), fake, WriteMode::Truncate).expect_err("a failure")
}

/// Neither a file nor parts are left.
fn nothing_left(fake: &Fake) {
    assert!(fake.object("a").is_none(), "no half file");
    assert!(fake.uploads.is_empty(), "no parts: {:?}", fake.requests);
}

#[test]
fn a_large_file_goes_up_in_parts() {
    let mut fake = large();
    send(&mut S3::default(), &mut fake, WriteMode::Truncate).expect("written");
    assert!(fake.data("a") == Some(fake.source.as_slice()));
    assert!(fake.uploads.is_empty());
    assert_eq!(fake.count("PUT /box/a?partNumber="), 3);
    assert_eq!(fake.count("partNumber=3&uploadId=up%2B"), 1);
}

#[test]
fn a_part_is_sent_again() {
    let mut fake = large();
    fake.fail("partNumber=2", Fault::Lost);
    fake.fail("partNumber=3", Fault::Answer(500, String::new()));
    send(&mut S3::default(), &mut fake, WriteMode::Truncate).expect("written");
    assert!(fake.data("a") == Some(fake.source.as_slice()));
    assert_eq!(fake.count("partNumber="), 5);
}

#[test]
fn an_upload_that_fails_is_aborted() {
    for request in ["partNumber=2", "POST /box/a?uploadId="] {
        let mut fake = large();
        fake.fail(request, Fault::Answer(403, error_body("AccessDenied")));
        let failure = failed(&mut fake);
        assert_eq!(failure.code(), Some(codes::NO_PERMISSION), "{request}");
        nothing_left(&fake);
    }
}

#[test]
fn a_stop_aborts_the_upload_at_once() {
    // Before the first part, between two, before the end.
    for after in [1, 2, 4] {
        let mut fake = large();
        fake.stop_after = Some(after);
        assert_eq!(failed(&mut fake).kind, FailureKind::Cancelled, "{after}");
        nothing_left(&fake);
        assert_eq!(fake.requests.len(), after + 1, "only the abort follows");
    }
}

#[test]
fn an_error_inside_the_good_answer_is_an_error() {
    let mut fake = large();
    let told = Fault::Answer(200, format!("  \n{}", error_body("InvalidPart")));
    fake.fail("POST /box/a?uploadId=", told);
    assert_eq!(failed(&mut fake).code(), Some(codes::REFUSED));
    nothing_left(&fake);
}

#[test]
fn an_internal_error_inside_the_good_answer_is_tried_again() {
    let mut fake = large();
    let told = Fault::Answer(200, error_body("InternalError"));
    fake.fail("POST /box/a?uploadId=", told);
    send(&mut S3::default(), &mut fake, WriteMode::Truncate).expect("the second try");
    assert!(fake.object("a").is_some());
}

/// The file is there and the server's last word is not: a lost connection, which rCommander waits for
/// and then compares the file.
#[test]
fn a_lost_answer_to_the_end_is_a_lost_connection() {
    let mut fake = large();
    fake.fail("POST /box/a?uploadId=", Fault::LostAnswer);
    assert_eq!(failed(&mut fake).code(), Some(HTTP_FAILED));
    assert!(
        fake.object("a").is_some(),
        "the file is not taken away again"
    );
}

/// The server answered, and not whether the file is made: no connection brings that.
#[test]
fn an_end_the_server_leaves_open_is_unconfirmed() {
    let mut fake = large();
    let told = Fault::Answer(200, "<Other/>".to_owned());
    fake.fail("POST /box/a?uploadId=", told);
    assert_eq!(failed(&mut fake).code(), Some(codes::UNCONFIRMED));
}

#[test]
fn a_new_large_file_replaces_nothing() {
    for conditions in [Conditions::Kept, Conditions::Refused] {
        let mut fake = large();
        fake.conditions = conditions;
        // Somebody else writes the file while the parts go up.
        fake.meanwhile = Some((
            "partNumber=3".into(),
            "box".into(),
            "a".into(),
            b"theirs".to_vec(),
        ));
        let sent = send(&mut S3::default(), &mut fake, WriteMode::CreateNew);
        assert_eq!(sent, Err(exists()), "{conditions:?}");
        assert_eq!(fake.data("a"), Some(&b"theirs"[..]));
        assert!(fake.uploads.is_empty());
    }
    let mut fake = large();
    fake.conditions = Conditions::Refused;
    send(&mut S3::default(), &mut fake, WriteMode::CreateNew).expect("written after a look");
}

/// The end of an upload over a version or a free name, its answer lost: the file is there, and nobody
/// can say whose it is. It is neither sent again over it nor called another program's.
#[test]
fn a_lost_answer_to_a_guarded_end_is_a_lost_connection() {
    for conditions in [Conditions::Kept, Conditions::Ignored, Conditions::Refused] {
        for new in [true, false] {
            let mut fake = large();
            fake.conditions = conditions;
            let mut s3 = S3::default();
            if conditions == Conditions::Refused {
                let refused = Fault::Answer(501, error_body("NotImplemented"));
                fake.fail("POST /box/a?uploadId=", refused);
            }
            fake.fail("POST /box/a?uploadId=", Fault::LostAnswer);
            let sent = if new {
                send(&mut s3, &mut fake, WriteMode::CreateNew)
            } else {
                fake.put("box", "a", b"old");
                let version = s3.stat_version(&mut fake, "/a").expect("asked");
                let version = version.expect("a strong ETag");
                s3.write_version(&mut fake, ("/a", &version), SRC)
            };
            let failure = sent.expect_err("nobody knows");
            let what = format!("{conditions:?} {new}");
            assert_eq!(failure.code(), Some(HTTP_FAILED), "{what}");
            let there = fake.object("a").expect("written");
            assert!(there.size > 3, "{what}: the new file");
        }
    }
}

#[test]
fn an_abort_that_fails_is_tried_with_the_next_call() {
    let mut fake = large();
    let mut s3 = S3::default();
    let mut broken = |fake: &mut Fake, lost: usize| {
        fake.fail(
            "partNumber=1",
            Fault::Answer(403, error_body("AccessDenied")),
        );
        for _ in 0..lost {
            fake.fail("DELETE", Fault::Lost);
        }
        send(&mut s3, fake, WriteMode::Truncate).expect_err("forbidden");
        let left = fake.uploads.len();
        s3.sweep(fake);
        assert!(s3.leftovers.is_empty());
        left
    };
    assert_eq!(broken(&mut fake, 3), 1);
    nothing_left(&fake);
    assert!(fake.logged.is_empty());
    broken(&mut fake, 6);
    assert_eq!(fake.logged.len(), 1, "said once, then given up");
}

#[test]
fn a_begin_without_an_answer_is_not_repeated() {
    let mut fake = large();
    fake.fail("POST /box/a?uploads=", Fault::Lost);
    failed(&mut fake);
    assert_eq!(fake.requests.len(), 1);
}
