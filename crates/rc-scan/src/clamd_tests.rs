use std::{os::unix::fs::PermissionsExt, time::UNIX_EPOCH};

use super::{
    fake::{FakeClamd, Mood, Script},
    *,
};
use crate::test_pattern;

const MAX: u64 = 100 * 1024 * 1024;

fn sample(bytes: &[u8]) -> Sample {
    Sample {
        name: "secret-name.txt".to_owned(),
        unit: 1,
        bytes: Arc::new(bytes.to_vec()),
    }
}

fn mood(mood: Mood) -> FakeClamd {
    FakeClamd::start(Script {
        mood,
        ..Script::default()
    })
}

/// A client that finds `fake` by itself.
fn client(fake: &FakeClamd, config: Option<&str>) -> Clamd {
    Clamd::with_places(None, MAX, fake.places(config))
}

#[tokio::test]
async fn a_finding_and_none() {
    let fake = mood(Mood::Honest);
    let clamd = client(&fake, None);
    assert_eq!(clamd.scan(sample(b"harmless")).await, Scanned::Clear);
    let mut long = vec![b'x'; 200_000];
    long.extend(test_pattern());
    assert_eq!(
        clamd.scan(sample(&long)).await,
        Scanned::found("Win.Test.EICAR_HDB-1")
    );
    // Each content whole and as it is, and no name.
    assert!(fake.contents() == [b"harmless".to_vec(), long]);
}

#[tokio::test]
async fn an_answer_that_is_no_result_is_never_no_finding() {
    let long: &'static [u8] = Vec::leak([b"stream: OK".repeat(1000), vec![0]].concat());
    for said in [
        b"stream: Can't open file ERROR\0".as_slice(),
        // Closed without a word, cut off, empty, too long, somebody else.
        b"",
        b"stream: OK",
        b"\0",
        long,
        b"220 mail.example ESMTP\0",
    ] {
        let fake = mood(Mood::Says(said));
        assert_eq!(
            client(&fake, None).scan(sample(b"content")).await,
            Scanned::Unchecked(Reason::ScannerAnswer),
            "{:?}",
            String::from_utf8_lossy(&said[..said.len().min(40)])
        );
    }
}

#[tokio::test]
async fn an_answer_that_never_comes_ends_the_waiting() {
    let fake = mood(Mood::Silent);
    let mut places = fake.places(None);
    places.times.reply = Duration::from_millis(100);
    let clamd = Clamd::with_places(None, MAX, places);
    assert_eq!(
        clamd.scan(sample(b"content")).await,
        Scanned::Unchecked(Reason::ScannerTimeout)
    );
}

#[tokio::test]
async fn ok_before_the_whole_content_is_no_result() {
    let fake = mood(Mood::Hasty);
    let clamd = client(&fake, None);
    assert_eq!(
        clamd.scan(sample(&vec![b'x'; 8 * 1024 * 1024])).await,
        Scanned::Unchecked(Reason::ScannerAnswer)
    );
}

#[tokio::test]
async fn another_service_gets_no_content() {
    let fake = FakeClamd::start(Script {
        pong: b"HTTP/1.1 400 Bad Request\0",
        ..Script::default()
    });
    let clamd = client(&fake, None);
    assert_eq!(clamd.info().await, Err(Reason::ScannerAnswer));
    assert_eq!(
        clamd.scan(sample(b"content")).await,
        Scanned::Unchecked(Reason::ScannerAnswer)
    );
    assert!(fake.contents().is_empty());
}

#[tokio::test]
async fn nothing_over_a_known_limit_is_sent() {
    let too_large = Scanned::Unchecked(Reason::TooLarge);
    let fake = mood(Mood::Honest);
    for limits in ["MaxFileSize 1K", "StreamMaxLength 1K", "MaxScanSize 1K"] {
        let clamd = client(&fake, Some(limits));
        assert_eq!(clamd.info().await.expect("a scanner").limit, 1024);
        assert_eq!(clamd.scan(sample(&[b'x'; 1025])).await, too_large);
    }
    // Without a configuration to read, what Debian's package allows.
    std::fs::remove_file(fake.root.join("clamd.conf")).expect("removes");
    let clamd = client(&fake, None);
    let limit = usize::try_from(UNKNOWN_LIMIT).expect("fits");
    assert_eq!(clamd.scan(sample(&vec![b'x'; limit + 1])).await, too_large);
    // The setting, below what clamd allows.
    let clamd = Clamd::with_places(None, 10, fake.places(None));
    assert_eq!(clamd.scan(sample(b"eleven byte")).await, too_large);
    assert!(fake.contents().is_empty());
    assert_eq!(clamd.scan(sample(b"ten bytes!")).await, Scanned::Clear);
}

#[tokio::test]
async fn a_limit_that_only_clamd_knows_is_too_large_too() {
    let fake = mood(Mood::Limit(100_000));
    let clamd = client(&fake, None);
    assert_eq!(
        clamd.scan(sample(&vec![b'x'; 400_000])).await,
        Scanned::Unchecked(Reason::TooLarge)
    );
}

#[tokio::test]
async fn making_a_scanner_touches_nothing() {
    let fake = mood(Mood::Honest);
    let clamd = client(&fake, None);
    clamd.close().await;
    // What clamd would skip does not reach it either.
    for tiny in [b"".as_slice(), b"12345"] {
        assert_eq!(
            clamd.scan(sample(tiny)).await,
            Scanned::Unchecked(Reason::TooSmall)
        );
    }
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(fake.connections(), 0);
    clamd.info().await.expect("a scanner");
    assert!(fake.connections() > 0);
}

#[tokio::test]
async fn a_socket_others_could_replace_gets_nothing() {
    let fake = mood(Mood::Honest);
    let mut places = fake.places(None);
    // The check includes the socket's own folder.
    places.base = fake.root.parent().map(Path::to_owned);
    std::fs::set_permissions(&fake.root, std::fs::Permissions::from_mode(0o777))
        .expect("permissions");
    let clamd = Clamd::with_places(None, MAX, places);
    assert_eq!(clamd.info().await, Err(Reason::ScannerRefused));
    assert_eq!(
        clamd.scan(sample(b"content")).await,
        Scanned::Unchecked(Reason::ScannerRefused)
    );
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(fake.connections(), 0);
}

/// A link in a folder others may write to leads nowhere, whatever it points at now.
#[tokio::test]
async fn a_link_others_could_replace_gets_nothing() {
    let fake = mood(Mood::Honest);
    let Address::Unix(socket) = &fake.address else {
        panic!("a socket");
    };
    let open = fake.root.join("open");
    std::fs::create_dir(&open).expect("folder");
    let link = open.join("clamd.sock");
    std::os::unix::fs::symlink(socket, &link).expect("a link");
    let mode = |bits| {
        std::fs::set_permissions(&open, std::fs::Permissions::from_mode(bits)).expect("mode");
    };
    let clamd = Clamd::with_places(Some(Address::Unix(link)), MAX, fake.places(None));
    mode(0o1777);
    assert_eq!(
        clamd.scan(sample(b"content")).await,
        Scanned::Unchecked(Reason::ScannerRefused)
    );
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(fake.connections(), 0);
    mode(0o755);
    assert_eq!(clamd.scan(sample(b"content")).await, Scanned::Clear);
}

#[tokio::test]
async fn info_says_what_is_known() {
    let fake = mood(Mood::Honest);
    let info = client(&fake, Some("AlertExceedsMax yes")).info().await;
    let info = info.expect("a scanner");
    assert_eq!(info.name, "ClamAV");
    assert_eq!(info.version.as_deref(), Some("1.5.5"));
    assert_eq!(info.limit, MAX);
    assert!(!info.silent_limits);
    let signatures = info.signatures.expect("signatures");
    assert_eq!(signatures.number, "27780");
    let day = Duration::from_hours(24);
    let built = UNIX_EPOCH + Duration::from_secs(1_790_843_102);
    assert!(!signatures.outdated(built + 6 * day));
    assert!(signatures.outdated(built + 8 * day));

    let quiet = FakeClamd::start(Script {
        version: b"COMMAND UNAVAILABLE\0",
        ..Script::default()
    });
    let info = client(&quiet, None).info().await.expect("a scanner");
    assert_eq!((info.version, info.signatures), (None, None));
    assert_eq!(info.limit, UNKNOWN_LIMIT);
    assert!(info.silent_limits);
}

#[tokio::test]
async fn a_configuration_counts_only_for_its_own_clamd() {
    let fake = mood(Mood::Honest);
    let lines = Some("AlertExceedsMax yes");
    let entered = Clamd::with_places(Some(fake.address.clone()), MAX, fake.places(lines));
    assert_eq!(entered.info().await.expect("a scanner").limit, MAX);

    let other = mood(Mood::Honest);
    let mut places = other.places(lines);
    places.base = Some(fake.root.clone());
    let entered = Clamd::with_places(Some(fake.address.clone()), MAX, places);
    let info = entered.info().await.expect("a scanner");
    assert_eq!(info.limit, UNKNOWN_LIMIT);
    assert!(info.silent_limits);
}

#[tokio::test]
async fn a_port_of_this_computer_works_when_entered() {
    let fake = FakeClamd::start_tcp(Script::default()).await;
    // Never found by itself.
    let clamd = client(&fake, Some("MaxFileSize 1M"));
    assert_eq!(clamd.info().await, Err(Reason::NoScanner));
    assert_eq!(fake.connections(), 0);

    let places = fake.places(Some("MaxFileSize 1M"));
    let clamd = Clamd::with_places(Some(fake.address.clone()), MAX, places);
    assert_eq!(clamd.info().await.expect("a scanner").limit, 1024 * 1024);
    assert_eq!(
        clamd.scan(sample(&test_pattern())).await,
        Scanned::found("Win.Test.EICAR_HDB-1")
    );
}

#[tokio::test]
async fn nobody_there_is_no_scanner() {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path().canonicalize().expect("a path");
    let path = root.join("clamd.sock");
    let places = |address: Option<Address>| {
        let places = Places {
            configs: Vec::new(),
            sockets: vec![path.clone()],
            base: Some(root.clone()),
            ..Places::default()
        };
        Clamd::with_places(address, MAX, places)
    };
    let found = places(None);
    assert_eq!(found.info().await, Err(Reason::NoScanner));
    let entered = places(Some(Address::Unix(path.clone())));
    assert_eq!(entered.info().await, Err(Reason::NoScanner));
    // The socket of a clamd that ended.
    drop(tokio::net::UnixListener::bind(&path).expect("binds"));
    assert_eq!(
        found.scan(sample(b"content")).await,
        Scanned::Unchecked(Reason::NoScanner)
    );
}
