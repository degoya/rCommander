use super::*;

#[test]
fn only_ok_is_no_finding() {
    assert_eq!(scanned("stream: OK"), Scanned::Clear);
    assert_eq!(
        scanned("stream: Win.Test.EICAR_HDB-1 FOUND"),
        Scanned::found("Win.Test.EICAR_HDB-1")
    );
    // A finding without a name is still one.
    assert_eq!(scanned("stream:  FOUND"), Scanned::found(""));
    for (reply, reason) in [
        ("INSTREAM size limit exceeded. ERROR", Reason::TooLarge),
        (
            "stream: Heuristics.Limits.Exceeded.MaxFileSize FOUND",
            Reason::ScannerLimit,
        ),
        ("stream: Heuristics.Encrypted.Zip FOUND", Reason::Encrypted),
        ("stream: Can't allocate memory ERROR", Reason::ScannerAnswer),
        ("stream: OK ERROR", Reason::ScannerAnswer),
        ("stream: NOT OK", Reason::ScannerAnswer),
        ("stream: ok", Reason::ScannerAnswer),
        ("OK", Reason::ScannerAnswer),
        ("", Reason::ScannerAnswer),
        ("UNKNOWN COMMAND", Reason::ScannerAnswer),
        ("COMMAND UNAVAILABLE", Reason::ScannerAnswer),
        ("COMMAND READ TIMED OUT", Reason::ScannerAnswer),
        ("HTTP/1.1 200 OK", Reason::ScannerAnswer),
    ] {
        assert_eq!(scanned(reply), Scanned::Unchecked(reason), "{reply:?}");
    }
}

#[test]
fn the_version_tells_engine_and_signatures() {
    assert_eq!(
        version("ClamAV 1.5.5/27780/Thu Oct  1 08:25:02 2026"),
        Ok(Version {
            engine: Some("1.5.5".to_owned()),
            signatures: Some(Signatures {
                number: "27780".to_owned(),
                built: Some(1_790_843_102),
            }),
        })
    );
    let bare = version("ClamAV 1.5.5").expect("a version");
    assert_eq!(bare.engine.as_deref(), Some("1.5.5"));
    assert_eq!(bare.signatures, None);
    assert_eq!(version("COMMAND UNAVAILABLE"), Ok(Version::default()));
    assert_eq!(version("SSH-2.0-x"), Err(Reason::ScannerAnswer));
}

#[test]
fn dates_are_counted_from_1970() {
    assert_eq!(seconds("Thu Jan  1 00:00:00 1970"), Some(0));
    assert_eq!(seconds("Tue Feb 29 12:00:00 2028"), Some(1_835_438_400));
    for bad in [
        "",
        "yesterday",
        "Thu Foo  1 00:00:00 1970",
        "Thu Jan 32 00:00:00 1970",
        "Thu Jan  1 00:00 1970",
        "Thu Jan  1 00:00:00 99999999999999",
    ] {
        assert_eq!(seconds(bad), None, "{bad:?}");
    }
}

#[test]
fn clamav_before_0_105_had_smaller_defaults() {
    let small = |reply: &str| version(reply).expect("a version").has_small_defaults();
    assert!(small("ClamAV 0.103.12/27780/x"));
    assert!(!small("ClamAV 0.105.0"));
    assert!(!small("ClamAV 1.0.9"));
    assert!(!small("ClamAV 1.6.0-rc"));
    assert!(!small("COMMAND UNAVAILABLE"));
}
