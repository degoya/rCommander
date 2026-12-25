//! What a step costs in requests (RC-120-27), counted by the test server: a read's look at the
//! path goes out beside its `OPEN`, and a copied file's time and rights go in one `SETSTAT`
//! without a look first. And what a file read out of order says when its session breaks (RC-130-79).

use std::{
    path::Path,
    time::{Duration, SystemTime},
};

use rc_vfs::{SetAttributes, Vfs};
use tokio::io::{AsyncReadExt, AsyncSeekExt};

use super::tests::Fixture;
use crate::{
    sftp::{SftpError, SftpLimits},
    testkit::SftpRequests,
};

/// A server whose requests the test counts.
async fn counted() -> (Fixture, SftpRequests) {
    let mut requests = SftpRequests::default();
    let fixture = Fixture::start(|serve| requests = serve.requests.clone()).await;
    (fixture, requests)
}

fn code<T>(result: rc_vfs::Result<T>) -> &'static str {
    match result {
        Ok(_) => "ok",
        Err(error) => error.code(),
    }
}

#[tokio::test]
async fn a_read_opens_beside_its_look_and_still_refuses_a_directory_or_nothing() {
    let (fixture, requests) = counted().await;
    std::fs::write(fixture.local("a.txt"), b"hello").expect("file");
    std::fs::create_dir(fixture.local("dir")).expect("dir");
    let (vfs, _session) = fixture.vfs().await;

    requests.clear();
    let mut stream = vfs.open_read(Path::new("/a.txt")).await.expect("open");
    let mut read = Vec::new();
    stream.read_to_end(&mut read).await.expect("read");
    assert_eq!(read, b"hello");
    assert_eq!(requests.count("stat /a.txt"), 1, "{:?}", requests.all());
    assert_eq!(requests.count("open /a.txt"), 1, "{:?}", requests.all());

    assert_eq!(
        code(vfs.open_read(Path::new("/dir")).await),
        "is_a_directory"
    );
    assert_eq!(
        code(vfs.open_read_seekable(Path::new("/dir")).await),
        "is_a_directory"
    );
    assert_eq!(
        code(vfs.open_read(Path::new("/missing.txt")).await),
        "not_found"
    );
    assert_eq!(
        code(vfs.open_read_at(Path::new("/missing.txt"), 3).await),
        "not_found"
    );
}

#[tokio::test]
async fn time_and_rights_go_in_one_setstat_without_a_look() {
    let (fixture, requests) = counted().await;
    std::fs::write(fixture.local("b.txt"), b"b").expect("file");
    let (vfs, _session) = fixture.vfs().await;
    let when = SystemTime::UNIX_EPOCH + Duration::from_secs(1_600_000_000);
    let rights = SetAttributes {
        mode: Some(0o640),
        readonly: None,
    };

    requests.clear();
    vfs.set_mtime_and_attributes(Path::new("/b.txt"), Some(when), rights)
        .await
        .expect("kept");
    assert_eq!(requests.all(), ["setstat /b.txt"], "one request, no look");
    let meta = std::fs::metadata(fixture.local("b.txt")).expect("meta");
    assert_eq!(meta.modified().expect("mtime"), when);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        assert_eq!(meta.permissions().mode() & 0o7777, 0o640);
    }

    // The time alone, and nothing at all.
    requests.clear();
    vfs.set_mtime_and_attributes(Path::new("/b.txt"), Some(when), SetAttributes::default())
        .await
        .expect("time");
    vfs.set_mtime_and_attributes(Path::new("/b.txt"), None, SetAttributes::default())
        .await
        .expect("nothing");
    assert_eq!(requests.all(), ["setstat /b.txt"]);

    // A time SFTP cannot carry: the rights are still kept, the time is unsupported.
    let early = SystemTime::UNIX_EPOCH - Duration::from_secs(1);
    let other = SetAttributes {
        mode: Some(0o600),
        readonly: None,
    };
    assert_eq!(
        code(
            vfs.set_mtime_and_attributes(Path::new("/b.txt"), Some(early), other)
                .await
        ),
        "unsupported"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = std::fs::metadata(fixture.local("b.txt"))
            .expect("meta")
            .permissions()
            .mode();
        assert_eq!(mode & 0o7777, 0o600);
    }
    assert_eq!(
        code(
            vfs.set_mtime_and_attributes(Path::new("/gone.txt"), Some(when), rights)
                .await
        ),
        "not_found"
    );
}

/// The session failure a stream's `error` carries.
fn session_failure(error: std::io::Error) -> Option<&'static str> {
    let error = rc_vfs::VfsError::from_io(error, "/elsewhere");
    SftpError::from_vfs(&error).map(SftpError::code)
}

/// RC-130-79: a zip or 7z on a server is read with seeks; its reads and seeks name a session that
/// ended or went silent as a transfer's do, so a job waits for it instead of failing.
#[tokio::test]
async fn a_seekable_read_names_the_session_that_broke() {
    for silent in [true, false] {
        let fixture = Fixture::start(|_| {}).await;
        std::fs::write(fixture.local("big.zip"), vec![7_u8; 2 << 20]).expect("file");
        let (vfs, session) = fixture
            .vfs_with(SftpLimits {
                request_timeout: Duration::from_secs(1),
                ..SftpLimits::default()
            })
            .await;
        let path = Path::new("/big.zip");
        let mut reads = vfs.open_read_seekable(path).await.expect("open");
        let mut seeks = vfs.open_read_seekable(path).await.expect("open");
        let mut some = [0_u8; 16];
        reads.read_exact(&mut some).await.expect("read");
        assert_eq!(some, [7_u8; 16]);
        assert!(!vfs.is_closed());

        if silent {
            fixture.server.freeze();
        } else {
            session.disconnect().await;
            tokio::time::timeout(Duration::from_secs(5), session.closed())
                .await
                .expect("the session ends");
        }
        let mut rest = Vec::new();
        let read = reads.read_to_end(&mut rest).await.expect_err("no answer");
        let sought = seeks
            .seek(std::io::SeekFrom::End(0))
            .await
            .expect_err("no answer");
        for failure in [session_failure(read), session_failure(sought)] {
            assert!(
                matches!(failure, Some("connection_lost" | "sftp_timeout")),
                "silent {silent}: {failure:?}"
            );
        }
        assert!(vfs.is_closed(), "the next use opens a new backend");
    }
}
