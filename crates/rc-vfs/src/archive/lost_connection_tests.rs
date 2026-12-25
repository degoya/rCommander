//! An archive on a backend whose connection breaks while it is read (RC-130-79): the failure is the
//! backend's own, whatever the format's decoder makes of it - never a damaged archive, a wrong
//! password or a file of another format.

use std::{
    io,
    path::Path,
    pin::Pin,
    sync::{Arc, Mutex},
    task::{Context, Poll},
};

use async_trait::async_trait;
use secrecy::SecretString;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncSeek, ReadBuf};

use crate::{
    LocalFs, ReadStream, Result, SeekStream, Vfs, VfsError,
    archive::{
        ArchiveFs, ArchivePassword, ArchiveSettings,
        test_support::{fixture, list},
    },
};

type Broken = Arc<Mutex<Option<io::ErrorKind>>>;

/// The local disk behind a connection: once `broken` is set, every read of a stream fails with it.
#[derive(Default)]
struct Line {
    local: LocalFs,
    broken: Broken,
}

impl Line {
    fn cut(&self, kind: io::ErrorKind) {
        *self.broken.lock().expect("broken") = Some(kind);
    }
}

struct Stream {
    inner: SeekStream,
    broken: Broken,
}

impl AsyncRead for Stream {
    fn poll_read(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let broken = *self.broken.lock().expect("broken");
        if let Some(kind) = broken {
            return Poll::Ready(Err(io::Error::new(kind, "the test line was cut")));
        }
        Pin::new(&mut self.inner).poll_read(context, buffer)
    }
}

impl AsyncSeek for Stream {
    fn start_seek(mut self: Pin<&mut Self>, position: io::SeekFrom) -> io::Result<()> {
        Pin::new(&mut self.inner).start_seek(position)
    }

    fn poll_complete(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<u64>> {
        Pin::new(&mut self.inner).poll_complete(context)
    }
}

#[async_trait]
impl crate::testing::Forward for Line {
    fn inner(&self) -> &dyn Vfs {
        &self.local
    }

    async fn open_read(&self, path: &Path) -> Result<ReadStream> {
        Ok(Box::new(Stream {
            inner: Vfs::open_read_seekable(&self.local, path).await?,
            broken: Arc::clone(&self.broken),
        }))
    }

    async fn open_read_seekable(&self, path: &Path) -> Result<SeekStream> {
        Ok(Box::new(Stream {
            inner: Vfs::open_read_seekable(&self.local, path).await?,
            broken: Arc::clone(&self.broken),
        }))
    }
}

/// How reading `entry` of the archive `name` fails when the line is cut with `kind` after its
/// listing.
async fn cut_after_listing(
    name: &str,
    entry: &str,
    password: Option<&str>,
    kind: io::ErrorKind,
) -> VfsError {
    let line = Arc::new(Line::default());
    let outer = Arc::clone(&line) as Arc<dyn Vfs>;
    let mut archive = ArchiveFs::open(outer, fixture(name), ArchiveSettings::default())
        .await
        .expect("readable")
        .expect("an archive");
    if let Some(password) = password {
        archive = archive.with_password(ArchivePassword::new(SecretString::from(password)));
    }
    assert!(!list(&archive, "/").await.is_empty(), "{name}");
    line.cut(kind);
    let entry = Path::new(entry);
    let mut stream = match Vfs::open_read(&archive, entry).await {
        Ok(stream) => stream,
        Err(error) => return error,
    };
    let mut bytes = Vec::new();
    match stream.read_to_end(&mut bytes).await {
        Ok(_) => panic!("{name} was read over a line that is cut"),
        Err(error) => VfsError::from_io(error, entry),
    }
}

fn assert_cut(error: &VfsError, kind: io::ErrorKind, name: &str) {
    assert!(
        matches!(error, VfsError::Io { source, .. } if source.kind() == kind),
        "{name}, {kind:?}: {error:?}"
    );
}

/// `UnexpectedEof` is what a cut TLS connection says, and what a decoder says of a file that ends
/// early: only the second is a damaged archive.
const KINDS: [io::ErrorKind; 2] = [
    io::ErrorKind::ConnectionAborted,
    io::ErrorKind::UnexpectedEof,
];

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_cut_line_is_a_lost_connection_in_every_format() {
    for name in [
        "tree.zip",
        "tree.7z",
        "tree.tar",
        "tree.tar.gz",
        "tree.tar.xz",
        "tree.tar.bz2",
        "tree.tar.zst",
    ] {
        for kind in KINDS {
            let error = cut_after_listing(name, "/hello.txt", None, kind).await;
            assert_cut(&error, kind, name);
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_cut_line_is_no_wrong_password() {
    for kind in KINDS {
        let error = cut_after_listing("encrypted.7z", "/secret.txt", Some("secret"), kind).await;
        assert_cut(&error, kind, "encrypted.7z");
    }
}
