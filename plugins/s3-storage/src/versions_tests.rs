use super::*;
use crate::S3;
use crate::errors::HTTP_FAILED;
use crate::test_support::{Conditions, Fake, Fault, OUT, SRC, error_body};

const SERVERS: [Conditions; 3] = [Conditions::Kept, Conditions::Ignored, Conditions::Refused];

fn on(conditions: Conditions, key: &str, data: &[u8]) -> (S3, Fake) {
    let mut fake = Fake::new().with(key, data);
    fake.conditions = conditions;
    (S3::default(), fake)
}

fn version(fake: &mut Fake, path: &str) -> String {
    let answer = stat_version(fake, path).expect("asked");
    answer.expect("a strong ETag")
}

fn part(
    s3: &mut S3,
    fake: &mut Fake,
    version: &str,
    window: (u64, u64),
) -> Result<Vec<u8>, Failure> {
    fake.sink.clear();
    s3.read_version(fake, ("/a", version), window, OUT)?;
    Ok(std::mem::take(&mut fake.sink))
}

fn meanwhile(fake: &mut Fake, request: &str, key: &str) {
    let theirs = b"theirs".to_vec();
    fake.meanwhile = Some((request.into(), "box".into(), key.into(), theirs));
}

/// A weak `ETag` may stand for different bytes, and one that breaks the contract's rules would be a
/// failure of the plugin: neither is a version. That of an upload in parts is one.
#[test]
fn only_a_strong_etag_is_a_version() {
    let long = format!("\"{}\"", "x".repeat(300));
    let parts = "\"d41d8cd98f00b204e9800998ecf8427e-3\"";
    for (etag, wanted) in [
        ("\"abc\"", Some("\"abc\"")),
        (parts, Some(parts)),
        ("W/\"abc\"", None),
        ("\"\"", None),
        ("", None),
        ("\"\u{e4}\"", None),
        (long.as_str(), None),
    ] {
        let mut fake = Fake::new().with("a", b"data");
        let all = fake.buckets.get_mut("box").expect("the bucket");
        all.get_mut("a").expect("the object").etag = etag.to_owned();
        let answer = stat_version(&mut fake, "/a").expect("asked");
        assert_eq!(answer.as_deref(), wanted, "{etag}");
    }
    let failure = stat_version(&mut Fake::new(), "/a").expect_err("no file");
    assert_eq!(failure.kind, FailureKind::NotFound);
}

#[test]
fn a_version_is_read_window_by_window_up_to_its_end() {
    for server in SERVERS {
        let (mut s3, mut fake) = on(server, "a", b"0123456789");
        let version = version(&mut fake, "/a");
        let mut whole = Vec::new();
        for offset in [0, 4, 8] {
            whole.extend(part(&mut s3, &mut fake, &version, (offset, 4)).expect("a part"));
        }
        assert_eq!(whole, b"0123456789", "{server:?}");
        assert_eq!(fake.count("HEAD"), 1, "only for the version");
        // rCommander asks once more behind a short window: known by now.
        let requests = fake.requests.len();
        let behind = part(&mut s3, &mut fake, &version, (10, 1)).expect("nothing");
        assert!(behind.is_empty());
        assert_eq!(fake.requests.len(), requests);
        // A store that never read it asks.
        let behind = part(&mut S3::default(), &mut fake, &version, (10, 1));
        assert_eq!(behind, Ok(Vec::new()), "{server:?}");
    }
    let (mut s3, mut fake) = on(Conditions::Kept, "a", b"data");
    let version = version(&mut fake, "/a");
    part(&mut s3, &mut fake, &version, (1, 2)).expect("a part");
    let sent = fake.headers.last().expect("a request");
    let wanted = [("Range", "bytes=1-2"), ("If-Match", version.as_str())];
    assert_eq!(
        *sent,
        wanted.map(|(name, value)| (name.to_owned(), value.to_owned()))
    );
}

#[test]
fn an_empty_version_has_no_bytes() {
    let (mut s3, mut fake) = on(Conditions::Kept, "a", b"");
    let version = version(&mut fake, "/a");
    assert_eq!(part(&mut s3, &mut fake, &version, (0, 9)), Ok(Vec::new()));
    fake.put("box", "a", b"");
    let again = part(&mut S3::default(), &mut fake, &version, (0, 9));
    assert_eq!(again, Err(other_version()));
}

/// The first bytes, later ones, and those behind the end; replaced once, and twice by the first
/// contents again.
#[test]
fn another_version_is_not_read() {
    for server in SERVERS {
        for (window, theirs) in [
            ((0, 4), &b"9876543210"[..]),
            ((4, 4), &b"9876543210"[..]),
            ((10, 1), &b"9876543210"[..]),
            ((4, 4), &b"0123456789"[..]),
        ] {
            let (_, mut fake) = on(server, "a", b"0123456789");
            let version = version(&mut fake, "/a");
            fake.put("box", "a", b"in between");
            fake.put("box", "a", theirs);
            let read = part(&mut S3::default(), &mut fake, &version, window);
            assert_eq!(read, Err(other_version()), "{server:?} {window:?}");
        }
    }
    let gone = part(&mut S3::default(), &mut Fake::new(), "\"v1\"", (0, 4));
    assert_eq!(gone, Err(Failure::of(FailureKind::NotFound)));
}

/// An answer that does not say which version it is, or not which part, proves nothing.
#[test]
fn an_answer_that_does_not_prove_its_version_is_none() {
    let (mut s3, mut fake) = on(Conditions::Ignored, "a", b"0123456789");
    let version = version(&mut fake, "/a");
    fake.fail("GET", Fault::Answer(206, "0123".into()));
    let read = part(&mut s3, &mut fake, &version, (0, 4));
    assert_eq!(read, Err(bad_answer()));

    let answer = |status, headers: &[(&str, &str)]| HttpResponse {
        status,
        headers: headers
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect(),
        body: Vec::new(),
    };
    let ranged = |range| extent(&answer(206, &[("Content-Range", range)]), 4, 4);
    assert_eq!(ranged("bytes 4-7/10"), Some((4, 10)));
    assert_eq!(ranged("bytes 4-5/6"), Some((2, 6)));
    for wrong in [
        "bytes 0-3/10",
        "bytes 4-6/10",
        "bytes 4-9/10",
        "bytes 4-7/*",
        "bytes 4-7/4",
        "4-7/10",
        "",
    ] {
        assert_eq!(ranged(wrong), None, "{wrong}");
    }
    let whole = answer(200, &[("Content-Length", "4")]);
    assert_eq!(extent(&whole, 0, 9), Some((4, 4)));
    assert_eq!(extent(&whole, 1, 9), None);
}

#[test]
fn a_file_is_removed_as_the_version_it_is() {
    for server in SERVERS {
        let (mut s3, mut fake) = on(server, "a", b"data");
        let version = version(&mut fake, "/a");
        s3.remove_version(&mut fake, ("/a", &version))
            .expect("removed");
        assert!(fake.object("a").is_none(), "{server:?}");

        // Replaced before the look: covered whatever the server knows.
        let (mut s3, mut fake) = on(server, "a", b"data");
        meanwhile(&mut fake, "HEAD", "a");
        let removed = s3.remove_version(&mut fake, ("/a", &version));
        assert_eq!(removed, Err(other_version()), "{server:?}");
        assert_eq!(fake.data("a"), Some(&b"theirs"[..]));
        assert_eq!(fake.count("DELETE"), 0);
    }
    // Between the look and the removal: the server's to see.
    let (mut s3, mut fake) = on(Conditions::Kept, "a", b"data");
    let version = version(&mut fake, "/a");
    meanwhile(&mut fake, "DELETE", "a");
    let removed = s3.remove_version(&mut fake, ("/a", &version));
    assert_eq!(removed, Err(other_version()));
    assert_eq!(fake.data("a"), Some(&b"theirs"[..]));
}

#[test]
fn a_removal_without_an_answer_is_looked_after() {
    let (mut s3, mut fake) = on(Conditions::Kept, "a", b"data");
    let version = version(&mut fake, "/a");
    fake.fail("DELETE", Fault::LostAnswer);
    s3.remove_version(&mut fake, ("/a", &version))
        .expect("it ran");
    assert_eq!(fake.count("DELETE"), 1, "never twice unseen");

    fake.put("box", "a", b"data");
    let version = self::version(&mut fake, "/a");
    fake.fail("DELETE", Fault::Lost);
    s3.remove_version(&mut fake, ("/a", &version))
        .expect("the second try");
    assert_eq!(fake.count("DELETE"), 3);
    assert!(fake.object("a").is_none());

    // It ran, and somebody wrote the file anew before the second try.
    for server in SERVERS {
        let (mut s3, mut fake) = on(server, "a", b"data");
        let version = self::version(&mut fake, "/a");
        if server == Conditions::Refused {
            fake.fail("DELETE", Fault::Answer(501, error_body("NotImplemented")));
        }
        fake.fail("DELETE", Fault::LostAnswer);
        // The look behind the DELETE whose answer is lost.
        let at = if server == Conditions::Refused { 6 } else { 4 };
        meanwhile(&mut fake, &format!("#{at} HEAD"), "a");
        let removed = s3.remove_version(&mut fake, ("/a", &version));
        assert_eq!(removed, Err(other_version()), "{server:?}");
        assert_eq!(fake.data("a"), Some(&b"theirs"[..]), "{server:?}");
    }
}

/// A write over a version is sent again with its condition: one that never arrived goes through, and
/// after one that did nobody can tell it from another program's here - for a write rCommander can, once
/// the connection it lost is back.
#[test]
fn a_write_without_an_answer_is_tried_again_or_left_open() {
    for server in [Conditions::Kept, Conditions::Ignored] {
        for fault in [Fault::Lost, Fault::Answer(503, error_body("SlowDown"))] {
            let (mut s3, mut fake) = on(server, "a", b"data");
            fake.source = b"new".to_vec();
            let version = version(&mut fake, "/a");
            fake.fail("PUT", fault);
            s3.write_version(&mut fake, ("/a", &version), SRC)
                .expect("the second try");
            assert_eq!(fake.data("a"), Some(&b"new"[..]));
            assert_eq!(fake.count("PUT"), 2);
            let sent = fake.headers.last().expect("a request");
            assert_eq!(*sent, [("If-Match".to_owned(), version)], "{server:?}");
        }
        let (mut s3, mut fake) = on(server, "a", b"data");
        fake.source = b"new".to_vec();
        let version = version(&mut fake, "/a");
        fake.fail("PUT", Fault::LostAnswer);
        let failure = s3
            .write_version(&mut fake, ("/a", &version), SRC)
            .expect_err("nobody knows");
        assert_eq!(failure.code(), Some(HTTP_FAILED), "{server:?}");
        assert_eq!(fake.count("PUT"), 1, "not over what is there now");
        assert_eq!(fake.data("a"), Some(&b"new"[..]));
    }
    // A renaming: the original stays, whoever wrote the target.
    let (mut s3, mut fake) = on(Conditions::Kept, "a", b"data");
    fake.put("box", "new", b"new");
    let version = version(&mut fake, "/a");
    fake.fail("PUT", Fault::LostAnswer);
    let failure = s3
        .rename_version(&mut fake, "/new", ("/a", &version))
        .expect_err("nobody knows");
    assert_eq!(failure.code(), Some(crate::codes::UNCONFIRMED));
    assert!(fake.object("new").is_some());
}

/// A server that does not know the condition gets the request without it only right after a look,
/// each time; a general `400` is a refusal, and nothing follows it.
#[test]
fn without_the_condition_nothing_goes_out_unseen() {
    for call in ["PUT", "DELETE", "COPY"] {
        let run = |s3: &mut S3, fake: &mut Fake, version: &str| match call {
            "PUT" => s3.write_version(fake, ("/a", version), SRC),
            "DELETE" => s3.remove_version(fake, ("/a", version)),
            _ => s3.rename_version(fake, "/new", ("/a", version)),
        };
        let method = if call == "DELETE" { "DELETE" } else { "PUT" };
        let ready = |server| {
            let (s3, mut fake) = on(server, "a", b"data");
            fake.put("box", "new", b"new");
            fake.source = b"new".to_vec();
            let version = version(&mut fake, "/a");
            (s3, fake, version)
        };
        // Replaced as the condition is refused.
        let (mut s3, mut fake, version) = ready(Conditions::Refused);
        meanwhile(&mut fake, method, "a");
        let done = run(&mut s3, &mut fake, &version);
        assert_eq!(done, Err(other_version()), "{call}");
        assert_eq!(fake.data("a"), Some(&b"theirs"[..]), "{call}");
        assert_eq!(fake.count(&format!("{method} /box/a")), 1, "{call}");

        for code in ["InvalidArgument", "InvalidRequest"] {
            let (mut s3, mut fake, version) = ready(Conditions::Kept);
            fake.fail(method, Fault::Answer(400, error_body(code)));
            run(&mut s3, &mut fake, &version).expect_err("refused");
            assert_eq!(fake.data("a"), Some(&b"data"[..]), "{call} {code}");
            assert_eq!(fake.count(&format!("{method} /box/a")), 1, "{call}");
        }
    }
}

/// A proxy that takes the `ETag` off: the file is read where the server is known to compare, which it
/// is asked once, and nowhere else.
#[test]
fn an_answer_without_its_etag_counts_when_the_server_compares() {
    let (mut s3, mut fake) = on(Conditions::Kept, "a", b"0123456789");
    let version = version(&mut fake, "/a");
    fake.strips = true;
    for (offset, wanted) in [(0, &b"0123"[..]), (4, b"4567"), (8, b"89")] {
        let read = part(&mut s3, &mut fake, &version, (offset, 4));
        assert_eq!(read.as_deref(), Ok(wanted));
    }
    assert_eq!(fake.count("GET"), 4, "three windows and one question");
    fake.put("box", "a", b"9876543210");
    let read = part(&mut s3, &mut fake, &version, (0, 4));
    assert_eq!(read, Err(other_version()));

    // A server too busy to say is asked again.
    let (mut s3, mut fake) = on(Conditions::Kept, "a", b"0123456789");
    let version = self::version(&mut fake, "/a");
    fake.strips = true;
    fake.fail("GET", Fault::Answer(206, "0123".into()));
    fake.fail("GET", Fault::Answer(503, error_body("SlowDown")));
    let read = part(&mut s3, &mut fake, &version, (0, 4));
    assert_eq!(read, Err(bad_answer()));
    let read = part(&mut s3, &mut fake, &version, (0, 4));
    assert_eq!(read.as_deref(), Ok(&b"0123"[..]));

    for server in [Conditions::Ignored, Conditions::Refused] {
        let (mut s3, mut fake) = on(server, "a", b"0123456789");
        let version = self::version(&mut fake, "/a");
        fake.strips = true;
        let read = part(&mut s3, &mut fake, &version, (0, 4));
        assert_eq!(read, Err(bad_answer()), "{server:?}");
    }
}

/// A weak `ETag` is no version: one question, one look of the reading, and none for a window.
#[test]
fn a_weak_etag_costs_no_request_a_window() {
    let (mut s3, mut fake) = on(Conditions::Kept, "a", b"0123456789");
    let all = fake.buckets.get_mut("box").expect("the bucket");
    all.get_mut("a").expect("the object").etag = "W/\"abc\"".to_owned();
    assert_eq!(s3.stat_version(&mut fake, "/a"), Ok(None));
    for offset in [0, 4, 8] {
        s3.read(&mut fake, "/a", offset, Some(4), OUT)
            .expect("a part");
    }
    assert_eq!((fake.count("HEAD"), fake.count("GET")), (2, 3));
}

#[test]
fn no_debug_output_shows_a_version() {
    let mut sizes = Sizes::default();
    sizes.note("/a", "\"v1\"", 1);
    let guard = Guard::Same(Version("\"v1\""));
    let onto = crate::write::Onto::Version(Version("\"v1\""));
    let mut s3 = S3::default();
    let mut fake = Fake::new().with("a", b"data");
    s3.read(&mut fake, "/a", 0, None, OUT).expect("read");
    assert_eq!(fake.object("a").expect("there").etag, "\"v1\"");
    let shown = format!("{sizes:?} {guard:?} {onto:?} {:?}", s3.versions);
    assert!(!shown.contains("v1"), "{shown}");
    assert!(shown.contains("Version(..)"));
}

/// In one request and in parts.
#[test]
fn a_file_is_written_over_the_version_agreed_to() {
    for size in [3, 17 * 1024 * 1024] {
        for server in SERVERS {
            let (mut s3, mut fake) = on(server, "a", b"data");
            fake.source = vec![7; size];
            let version = version(&mut fake, "/a");
            s3.write_version(&mut fake, ("/a", &version), SRC)
                .expect("written");
            assert_eq!(fake.data("a").map(<[u8]>::len), Some(size));

            fake.put("box", "a", b"theirs");
            let written = s3.write_version(&mut fake, ("/a", &version), SRC);
            assert_eq!(written, Err(other_version()), "{server:?} {size}");
            assert_eq!(fake.data("a"), Some(&b"theirs"[..]));
            assert!(fake.uploads.is_empty());
        }
        let (mut s3, mut fake) = on(Conditions::Kept, "a", b"data");
        fake.source = vec![7; size];
        let version = version(&mut fake, "/a");
        let last = if size > 3 { "partNumber=2" } else { "PUT" };
        meanwhile(&mut fake, last, "a");
        let written = s3.write_version(&mut fake, ("/a", &version), SRC);
        assert_eq!(written, Err(other_version()), "{size}");
        assert_eq!(fake.data("a"), Some(&b"theirs"[..]));
        assert!(fake.uploads.is_empty(), "no part is left");
    }
}

/// The parts take their time: a server that ignores the condition is asked before the end.
#[test]
fn a_file_replaced_while_the_parts_go_up_stays() {
    for server in SERVERS {
        let (mut s3, mut fake) = on(server, "a", b"data");
        fake.source = vec![7; 17 * 1024 * 1024];
        let version = version(&mut fake, "/a");
        meanwhile(&mut fake, "partNumber=1", "a");
        let written = s3.write_version(&mut fake, ("/a", &version), SRC);
        assert_eq!(written, Err(other_version()), "{server:?}");
        assert_eq!(fake.data("a"), Some(&b"theirs"[..]));
        assert!(fake.uploads.is_empty());
    }
}

#[test]
fn a_file_is_renamed_onto_the_version_agreed_to() {
    for server in SERVERS {
        let (mut s3, mut fake) = on(server, "a", b"old");
        fake.put("box", "new", b"new");
        let version = version(&mut fake, "/a");
        s3.rename_version(&mut fake, "/new", ("/a", &version))
            .expect("replaced");
        assert_eq!(fake.data("a"), Some(&b"new"[..]), "{server:?}");
        assert!(fake.object("new").is_none());

        fake.put("box", "new", b"newer");
        let renamed = s3.rename_version(&mut fake, "/new", ("/a", &version));
        assert_eq!(renamed, Err(other_version()), "{server:?}");
        assert_eq!(fake.data("a"), Some(&b"new"[..]));
        assert_eq!(fake.data("new"), Some(&b"newer"[..]));
    }
    let (mut s3, mut fake) = on(Conditions::Kept, "a", b"old");
    fake.put("box", "new", b"new");
    let version = version(&mut fake, "/a");
    meanwhile(&mut fake, "PUT", "a");
    let renamed = s3.rename_version(&mut fake, "/new", ("/a", &version));
    assert_eq!(renamed, Err(other_version()), "not the original's fault");
    assert_eq!(fake.data("a"), Some(&b"theirs"[..]));
    assert!(fake.object("new").is_some());
}

/// An original replaced after the last look of a renaming, where the server compares.
#[test]
fn a_renamed_original_is_removed_as_what_was_copied() {
    let (mut s3, mut fake) = on(Conditions::Kept, "a", b"data");
    meanwhile(&mut fake, "DELETE", "a");
    let failure = s3
        .rename(&mut fake, "/a", "/b", false)
        .expect_err("half done");
    assert_eq!(failure.code(), Some(crate::codes::SOURCE_LEFT));
    assert_eq!(fake.data("a"), Some(&b"theirs"[..]));
    assert_eq!(fake.data("b"), Some(&b"data"[..]));
}

#[test]
fn a_refusal_of_the_server_is_told_as_it_is() {
    let (mut s3, mut fake) = on(Conditions::Kept, "a", b"data");
    let version = version(&mut fake, "/a");
    for request in ["GET", "DELETE"] {
        let denied = Fault::Answer(403, error_body("AccessDenied"));
        fake.fail(request, denied);
        let failure = match request {
            "GET" => part(&mut s3, &mut fake, &version, (0, 4)).map(drop),
            _ => s3.remove_version(&mut fake, ("/a", &version)),
        };
        let failure = failure.expect_err("forbidden");
        assert_eq!(failure.code(), Some(crate::codes::NO_PERMISSION));
    }
}
