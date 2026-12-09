//! What a step costs in requests (RC-120-27), counted by the test server: a read's look at the
//! path goes out beside its `OPEN`, and a copied file's time and rights go in one `SETSTAT`
//! without a look first.

use std::{
    path::Path,
    time::{Duration, SystemTime},
};

use rc_vfs::{SetAttributes, Vfs};
use tokio::io::AsyncReadExt;

use super::tests::Fixture;
use crate::testkit::SftpRequests;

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
