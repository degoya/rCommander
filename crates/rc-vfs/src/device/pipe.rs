//! A file read off a device as a stream: the session's blocking download feeds a bounded channel
//! of chunks, the caller reads them as an [`AsyncRead`]. The download runs at most a few chunks
//! ahead of the reader and stops once the reader is dropped; a download that ends short of the
//! file's size is an error, never a quiet end. While a reader lives it counts as an open download
//! of its device, which streams no upload beside it (`upload.rs`).

use std::{
    future::{Future as _, poll_fn},
    io,
    path::{Path, PathBuf},
    pin::Pin,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    task::{Context, Poll, ready},
    time::Duration,
};

use tokio::{
    io::{AsyncRead, ReadBuf},
    sync::mpsc,
    time::{Instant, Sleep, sleep_until},
};

use super::{Session, Sink};
use crate::recover::LockOrRecover as _;
use crate::{ReadStream, Result, VfsError};

/// Chunks the download may be ahead of the reader.
const DEPTH: usize = 4;

type Message = io::Result<Vec<u8>>;

/// The downloads of one device.
#[derive(Default)]
pub(super) struct Downloads {
    /// Those whose reader is open now.
    open: AtomicUsize,
    /// When the device last sent something, for any of them: its one thread sends one file at a
    /// time, so a file that waits behind another one is not waiting for a device that hangs.
    heard: Mutex<Option<Instant>>,
}

impl Downloads {
    pub(super) fn any_open(&self) -> bool {
        self.open.load(Ordering::SeqCst) > 0
    }

    pub(super) fn hear(&self) {
        *self.heard.lock_or_recover("device.heard") = Some(Instant::now());
    }

    /// When a wait that began at `since` has lasted `limit` without a word from the device.
    pub(super) fn deadline(&self, since: Instant, limit: Duration) -> Instant {
        let heard = *self.heard.lock_or_recover("device.heard");
        heard.map_or(since, |heard| heard.max(since)) + limit
    }
}

/// One open download in its device's count, until it is dropped.
struct Open(Arc<Downloads>);

impl Open {
    fn new(downloads: Arc<Downloads>) -> Self {
        downloads.open.fetch_add(1, Ordering::SeqCst);
        Self(downloads)
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        self.0.open.fetch_sub(1, Ordering::SeqCst);
    }
}

/// The reader's end.
struct PipeReader {
    rx: mpsc::Receiver<Message>,
    chunk: Vec<u8>,
    offset: usize,
    received: u64,
    /// The file's size: a download that closes short of it failed.
    expected: u64,
    done: bool,
    /// How long the device may send nothing at all before a read fails.
    limit: Duration,
    /// Since when the reader waits for the next chunk, and the timer of that wait.
    waiting: Option<(Instant, Pin<Box<Sleep>>)>,
    path: PathBuf,
    open: Open,
}

impl PipeReader {
    /// The next message, or [`VfsError::TimedOut`] once the device has sent nothing for the limit.
    fn poll_message(&mut self, cx: &mut Context<'_>) -> Poll<io::Result<Option<Message>>> {
        if let Poll::Ready(message) = self.rx.poll_recv(cx) {
            self.waiting = None;
            return Poll::Ready(Ok(message));
        }
        let (downloads, limit) = (&self.open.0, self.limit);
        let (since, timer) = self.waiting.get_or_insert_with(|| {
            let now = Instant::now();
            (now, Box::pin(sleep_until(now + limit)))
        });
        loop {
            ready!(timer.as_mut().poll(cx));
            let deadline = downloads.deadline(*since, limit);
            if deadline <= Instant::now() {
                break;
            }
            timer.as_mut().reset(deadline);
        }
        // Nothing more is taken: what the device still sends ends its download there.
        self.done = true;
        self.waiting = None;
        self.rx.close();
        let error = VfsError::TimedOut {
            path: self.path.clone(),
            seconds: limit.as_secs(),
        };
        Poll::Ready(Err(error.into_io()))
    }

    fn accept(&mut self, message: Option<Message>) -> io::Result<()> {
        match message {
            Some(Ok(chunk)) => {
                self.received = self.received.saturating_add(chunk.len() as u64);
                self.chunk = chunk;
                self.offset = 0;
                Ok(())
            }
            Some(Err(error)) => {
                self.done = true;
                Err(error)
            }
            None => {
                self.done = true;
                if self.received < self.expected {
                    return Err(io::Error::new(
                        io::ErrorKind::UnexpectedEof,
                        "the device stopped before the end of the file",
                    ));
                }
                Ok(())
            }
        }
    }
}

impl AsyncRead for PipeReader {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        loop {
            if this.offset < this.chunk.len() {
                let count = buf.remaining().min(this.chunk.len() - this.offset);
                buf.put_slice(&this.chunk[this.offset..this.offset + count]);
                this.offset += count;
                return Poll::Ready(Ok(()));
            }
            if this.done {
                return Poll::Ready(Ok(()));
            }
            let message = ready!(this.poll_message(cx))?;
            this.accept(message)?;
        }
    }
}

/// The file `id` of `size` bytes at `path`, downloaded by `session` on a blocking thread and
/// counted in `open` while its reader lives. Answers once the first chunk, the end or the error
/// is there, so a file that cannot be read fails here, typed. A device that sends nothing for
/// `limit`, to this reader or another, is [`VfsError::TimedOut`], at the first chunk and at every
/// later one; what it still sends is dropped, and the download ends there.
pub(super) async fn download(
    session: Arc<dyn Session>,
    id: String,
    size: u64,
    path: &Path,
    downloads: Arc<Downloads>,
    limit: Duration,
) -> Result<ReadStream> {
    let heard = Arc::clone(&downloads);
    let open = Open::new(downloads);
    let (tx, rx) = mpsc::channel::<Message>(DEPTH);
    let failed = tx.clone();
    let owned = path.to_path_buf();
    tokio::task::spawn_blocking(move || {
        let sink: Sink = Box::new(move |chunk: &[u8]| {
            heard.hear();
            tx.blocking_send(Ok(chunk.to_vec())).is_ok()
        });
        if let Err(error) = session.download(&id, sink) {
            // A reader that has gone needs the error no more.
            let _ = failed.blocking_send(Err(error.on(owned).into_io()));
        }
    });
    let mut reader = PipeReader {
        rx,
        chunk: Vec::new(),
        offset: 0,
        received: 0,
        expected: size,
        done: false,
        limit,
        waiting: None,
        path: path.to_path_buf(),
        open,
    };
    let first = poll_fn(|cx| reader.poll_message(cx)).await;
    first
        .and_then(|message| reader.accept(message))
        .map_err(|error| VfsError::from_io(error, path))?;
    Ok(Box::new(reader))
}
