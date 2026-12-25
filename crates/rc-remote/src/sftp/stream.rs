//! The file streams of [`SftpVfs`](super::SftpVfs) as a copy reads and writes them: a
//! russh-sftp `File` whose I/O errors say what they are (RC-060-07).
//!
//! The client reports a closed channel or a stalled request mid-stream as a plain `Other` error
//! that only wraps its own error type. Here such an error becomes the backend's own
//! `connection_lost` or `sftp_timeout` (a [`VfsError`] inside the I/O error, which
//! [`VfsError::from_io`] gets back) and marks the backend closed - so the operations queue knows
//! the connection went, keeps the part file and resumes on a new session. Any other error passes
//! unchanged; the server's own texts stay out of it as before. A file read out of order - a zip or
//! 7z on the server - is the same stream with its seeks (RC-130-79).
//!
//! An upload that created its file owner-only gives it its rights when it shuts down cleanly
//! ([`Settle`], RC-080-67); one that breaks off leaves the part owner-only.

use std::{
    future::Future,
    io::{self, SeekFrom},
    path::PathBuf,
    pin::Pin,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    task::{Context, Poll, ready},
};

use russh_sftp::{
    client::{RawSftpSession, error::Error, fs::File},
    protocol::FileAttributes,
};
use tokio::io::{AsyncRead, AsyncSeek, AsyncWrite, AsyncWriteExt as _, ReadBuf};

use super::error::SftpError;

/// What a completed upload still owes its file: the rights it gets once it is whole.
pub(super) struct Settle {
    pub raw: Arc<RawSftpSession>,
    pub wire: String,
    pub mode: u32,
}

impl Settle {
    /// `SETSTAT` with the rights; a refusal leaves the file owner-only, the safe side, and is
    /// logged as a warning: the upload stands, but without the rights it was to get
    /// (RC-120-26).
    async fn run(self) {
        let change = FileAttributes {
            permissions: Some(self.mode),
            ..FileAttributes::empty()
        };
        if self.raw.setstat(self.wire, change).await.is_err() {
            tracing::warn!("the server kept an upload owner-only: it refused the rights");
        }
    }
}

/// A file being given its attributes and closed.
type Closing = Pin<Box<dyn Future<Output = io::Result<()>> + Send>>;

/// A file of the server, read or written by a transfer.
pub(super) struct TransferFile {
    /// `None` once the closing took it.
    file: Option<File>,
    path: PathBuf,
    /// The backend's "closed" flag, set when the stream finds the session gone.
    lost: Arc<AtomicBool>,
    timeout_secs: u64,
    /// The rights to give an upload's file after its clean close.
    settle: Option<Settle>,
    settling: Option<Pin<Box<dyn Future<Output = ()> + Send>>>,
    /// What the file is given over its open handle right before it is closed (RC-120-78), and the
    /// closing that does it.
    last: Option<FileAttributes>,
    closing: Option<Closing>,
    /// The file's own close is done; a later poll only finishes the settling.
    closed: bool,
}

impl TransferFile {
    pub(super) fn new(file: File, path: PathBuf, lost: Arc<AtomicBool>, timeout_secs: u64) -> Self {
        Self {
            file: Some(file),
            path,
            lost,
            timeout_secs,
            settle: None,
            settling: None,
            last: None,
            closing: None,
            closed: false,
        }
    }

    /// The stream with `settle` to run after its clean close.
    pub(super) fn settling_with(mut self, settle: Option<Settle>) -> Self {
        self.settle = settle;
        self
    }

    /// The stream whose file gets `last` by its handle - whatever its name is by then - before
    /// it is closed. A refusal fails the stream: the file would be root's instead of its owner's.
    pub(super) fn closing_with(mut self, last: FileAttributes) -> Self {
        self.last = Some(last);
        self
    }

    /// `error` typed: a lost or stalled session as the backend's error, anything else as it is.
    fn typed(&self, error: io::Error) -> io::Error {
        let failure = error
            .get_ref()
            .and_then(|inner| inner.downcast_ref::<Error>())
            .and_then(|inner| SftpError::of_client(inner, self.timeout_secs));
        typed_failure(failure, &self.path, &self.lost).unwrap_or(error)
    }
}

/// The I/O error of a session failure that ends the stream: `connection_lost` or `sftp_timeout`,
/// with the backend marked closed; `None` for anything else.
pub(super) fn typed_failure(
    failure: Option<SftpError>,
    path: &std::path::Path,
    lost: &AtomicBool,
) -> Option<io::Error> {
    match failure {
        Some(failure @ (SftpError::ConnectionLost | SftpError::Timeout { .. })) => {
            lost.store(true, Ordering::SeqCst);
            Some(failure.into_vfs(path).into_io())
        }
        _ => None,
    }
}

impl AsyncRead for TransferFile {
    fn poll_read(
        self: Pin<&mut Self>,
        context: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        let Some(file) = this.file.as_mut() else {
            return Poll::Ready(Err(over()));
        };
        match Pin::new(file).poll_read(context, buffer) {
            Poll::Ready(Err(error)) => Poll::Ready(Err(this.typed(error))),
            other => other,
        }
    }
}

impl AsyncSeek for TransferFile {
    fn start_seek(self: Pin<&mut Self>, position: SeekFrom) -> io::Result<()> {
        let this = self.get_mut();
        let Some(file) = this.file.as_mut() else {
            return Err(over());
        };
        Pin::new(file)
            .start_seek(position)
            .map_err(|error| this.typed(error))
    }

    fn poll_complete(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<u64>> {
        let this = self.get_mut();
        let Some(file) = this.file.as_mut() else {
            return Poll::Ready(Err(over()));
        };
        match Pin::new(file).poll_complete(context) {
            Poll::Ready(Err(error)) => Poll::Ready(Err(this.typed(error))),
            other => other,
        }
    }
}

impl AsyncWrite for TransferFile {
    fn poll_write(
        self: Pin<&mut Self>,
        context: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<io::Result<usize>> {
        let this = self.get_mut();
        let Some(file) = this.file.as_mut() else {
            return Poll::Ready(Err(over()));
        };
        match Pin::new(file).poll_write(context, bytes) {
            Poll::Ready(Err(error)) => Poll::Ready(Err(this.typed(error))),
            other => other,
        }
    }

    fn poll_flush(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        let Some(file) = this.file.as_mut() else {
            return Poll::Ready(Err(over()));
        };
        match Pin::new(file).poll_flush(context) {
            Poll::Ready(Err(error)) => Poll::Ready(Err(this.typed(error))),
            other => other,
        }
    }

    fn poll_shutdown(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        if let Some(last) = this.last.take() {
            // The stream is over with its shutdown: the handle goes along.
            this.closing = this.file.take().map(|file| close_with(file, last));
        }
        if let Some(closing) = this.closing.as_mut() {
            let done = ready!(closing.as_mut().poll(context));
            this.closing = None;
            this.closed = true;
            return Poll::Ready(done.map_err(|error| this.typed(error)));
        }
        if !this.closed {
            let Some(file) = this.file.as_mut() else {
                return Poll::Ready(Err(over()));
            };
            match ready!(Pin::new(file).poll_shutdown(context)) {
                Ok(()) => this.closed = true,
                Err(error) => return Poll::Ready(Err(this.typed(error))),
            }
        }
        if let Some(settle) = this.settle.take() {
            this.settling = Some(Box::pin(settle.run()));
        }
        if let Some(settling) = this.settling.as_mut() {
            ready!(settling.as_mut().poll(context));
            this.settling = None;
        }
        Poll::Ready(Ok(()))
    }
}

/// Writes out what `file` still holds, gives it `last` over its handle and closes it.
fn close_with(mut file: File, last: FileAttributes) -> Closing {
    Box::pin(async move {
        file.flush().await?;
        let given = file.set_metadata(last).await;
        file.shutdown().await?;
        given.map_err(io::Error::other)
    })
}

/// The stream was shut down.
fn over() -> io::Error {
    io::Error::new(io::ErrorKind::BrokenPipe, "the file is closed")
}

#[cfg(test)]
#[path = "stream_tests.rs"]
mod tests;
