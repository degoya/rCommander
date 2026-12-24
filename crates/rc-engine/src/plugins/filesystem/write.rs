//! A file written into a plugin's tree (`docs/plugins.md`, "Writing"): one `write` call whose
//! source is fed by the stream that is written, through a pipe of [`PIPE`] bytes.
//!
//! The contract tells a plugin the size first. Where it is known ([`TreeWriter::sized`]) the bytes
//! stream; where it is not ([`Spool`]) they are kept in a temporary file first and handed over as
//! the stream is shut down. A stream shut down is a file that is whole: one that is only dropped
//! fails its source, so the plugin's write fails and a tree of whole writes shows nothing. The
//! plugin gets a file's last bytes only then, and is not called for an empty file before: until
//! the end nobody knows whether the source has grown since it was measured.

use std::{
    io::{self, SeekFrom},
    path::{Path, PathBuf},
    pin::Pin,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    task::{Context, Poll, ready},
};

use async_trait::async_trait;
use rc_plugin_api::{SourceInfo, filesystem::WriteMode};
use rc_plugin_host::{MAX_PART_BYTES, SourceReader};
use rc_vfs::FileVersion;
use tokio::io::{
    AsyncReadExt as _, AsyncSeekExt as _, AsyncWrite, AsyncWriteExt as _, DuplexStream,
};

use super::{
    call::Call,
    errors::{bad_output, of_version, stream_error},
    pool::Urgency,
    vfs::TreeVfs,
};
use crate::recover::LogPanic as _;

/// Bytes on their way between the job and the plugin.
const PIPE: usize = 1024 * 1024;
/// Bytes behind the plugin's last read that it may read once more.
const KEPT: u64 = 1024 * 1024;
/// The most that is kept of a file, whatever part a plugin named last.
const KEPT_PART: u64 = MAX_PART_BYTES + KEPT;
const CHUNK: usize = 64 * 1024;

/// What a file is written onto.
#[derive(Clone)]
pub(super) enum Onto {
    /// Whatever is there, as the mode has it.
    Mode(WriteMode),
    /// This version alone, which the file replaces (RC-130-13).
    Version(FileVersion),
}

fn failed(reason: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, reason)
}

/// What the writer and the source of one file tell each other.
#[derive(Default)]
struct Progress {
    /// Every byte was written: the end of the pipe is the end of the file.
    whole: AtomicBool,
    /// How far the plugin read.
    taken: AtomicU64,
}

struct Pipe {
    reader: DuplexStream,
    /// The last bytes read out of the pipe, from `start` in the source on.
    kept: Vec<u8>,
    start: u64,
    ended: bool,
}

/// The source of a file that is being written, read front to back.
struct Stream {
    info: SourceInfo,
    pipe: tokio::sync::Mutex<Pipe>,
    /// Where the part starts that a request to a server carries: it may be read again whole.
    held_from: AtomicU64,
    progress: Arc<Progress>,
    /// A source shorter than announced is no error: the part it leaves is continued.
    may_end_early: bool,
}

#[async_trait]
impl SourceReader for Stream {
    fn info(&self) -> SourceInfo {
        self.info.clone()
    }

    fn hold_from(&self, offset: u64) {
        self.held_from.store(offset, Ordering::SeqCst);
    }

    async fn read_at(&self, offset: u64, length: usize) -> io::Result<Vec<u8>> {
        let mut pipe = self.pipe.lock().await;
        if offset < pipe.start {
            return Err(failed("a file is written front to back"));
        }
        let end = offset.saturating_add(length as u64).min(self.info.size);
        // With the last bytes a plugin can finish the file, so they wait until it is whole.
        let last = end == self.info.size;
        while (last || pipe.start + (pipe.kept.len() as u64) < end) && !pipe.ended {
            // What lies before the bytes that may be read again is let go.
            let floor = offset
                .saturating_sub(KEPT)
                .min(self.held_from.load(Ordering::SeqCst))
                .max(offset.saturating_sub(KEPT_PART));
            let over = floor.saturating_sub(pipe.start);
            let over =
                usize::try_from(over).map_or(pipe.kept.len(), |over| over.min(pipe.kept.len()));
            pipe.kept.drain(..over);
            pipe.start += over as u64;
            let mut chunk = vec![0_u8; CHUNK];
            let read = pipe.reader.read(&mut chunk).await?;
            if read > 0 {
                pipe.kept.extend_from_slice(&chunk[..read]);
                continue;
            }
            pipe.ended = true;
        }
        let have = pipe.start + pipe.kept.len() as u64;
        if (last || have < end) && !self.progress.whole.load(Ordering::SeqCst) {
            // The writer let the file go before it was whole.
            return Err(io::Error::from(io::ErrorKind::BrokenPipe));
        }
        if have < end && !self.may_end_early {
            return Err(failed("the file is shorter than it was"));
        }
        let from = usize::try_from(offset - pipe.start).unwrap_or(usize::MAX);
        let to = usize::try_from(end.min(have).saturating_sub(pipe.start)).unwrap_or(usize::MAX);
        self.progress
            .taken
            .fetch_max(end.min(have), Ordering::SeqCst);
        Ok(pipe.kept.get(from..to).unwrap_or_default().to_vec())
    }
}

/// Starts the plugin's write.
type Start = Box<dyn FnOnce() -> Call<()> + Send>;

/// The write stream of a file whose size is known.
pub(super) struct TreeWriter {
    /// `None` once it is shut down.
    pipe: Option<DuplexStream>,
    /// The call of an empty file, which starts as the stream is shut down: no byte would hold it up.
    start: Option<Start>,
    /// `None` before it started and once the plugin answered.
    call: Option<Call<()>>,
    progress: Arc<Progress>,
    path: PathBuf,
    size: u64,
    written: u64,
    /// The plugin's call ended while bytes were still to come.
    broken: bool,
}

impl TreeWriter {
    /// The plugin's write of `size` bytes to `path`, `wire` to the plugin; started at once unless
    /// there are none.
    pub(super) fn sized(vfs: &TreeVfs, path: &Path, wire: String, onto: Onto, size: u64) -> Self {
        let (writer, reader) = tokio::io::duplex(PIPE);
        let progress = Arc::new(Progress::default());
        let source = Arc::new(Stream {
            info: info_of(path, size),
            held_from: AtomicU64::new(u64::MAX),
            pipe: tokio::sync::Mutex::new(Pipe {
                reader,
                kept: Vec::new(),
                start: 0,
                ended: false,
            }),
            progress: Arc::clone(&progress),
            may_end_early: vfs.tree.features.continues_parts(),
        });
        let vfs = vfs.clone();
        // The source fails by itself once its writer is gone.
        let start: Start = Box::new(move || start_write(&vfs, wire, onto, source, Arc::default()));
        let (start, call) = match size {
            0 => (Some(start), None),
            _ => (None, Some(start())),
        };
        Self {
            pipe: Some(writer),
            start,
            call,
            progress,
            path: path.to_path_buf(),
            size,
            written: 0,
            broken: false,
        }
    }

    /// The plugin's answer, once.
    fn poll_answer(&mut self, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        let Some(call) = &mut self.call else {
            return Poll::Ready(Err(io::Error::from(io::ErrorKind::BrokenPipe)));
        };
        let answer = ready!(Pin::new(call).poll(context));
        self.call = None;
        Poll::Ready(answer.map_err(|failure| stream_error(&failure, &self.path)))
    }

    /// The error of a plugin that stopped reading: its own, or that it claims to be done.
    fn poll_broken(&mut self, context: &mut Context<'_>) -> Poll<io::Error> {
        self.broken = true;
        self.poll_answer(context).map(|answer| match answer {
            Ok(()) => stream_error(&bad_output().into(), &self.path),
            Err(error) => error,
        })
    }
}

impl AsyncWrite for TreeWriter {
    fn poll_write(
        self: Pin<&mut Self>,
        context: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<io::Result<usize>> {
        let this = self.get_mut();
        if this.broken {
            return this.poll_broken(context).map(Err);
        }
        if bytes.is_empty() {
            return Poll::Ready(Ok(0));
        }
        let left = usize::try_from(this.size - this.written).unwrap_or(usize::MAX);
        if left == 0 {
            return Poll::Ready(Err(failed("the file is longer than it was")));
        }
        let Some(pipe) = &mut this.pipe else {
            return Poll::Ready(Err(io::Error::from(io::ErrorKind::BrokenPipe)));
        };
        let bytes = &bytes[..bytes.len().min(left)];
        match ready!(Pin::new(pipe).poll_write(context, bytes)) {
            Ok(count) => {
                this.written += count as u64;
                Poll::Ready(Ok(count))
            }
            Err(_) => this.poll_broken(context).map(Err),
        }
    }

    fn poll_flush(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }

    fn poll_shutdown(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        if this.broken {
            return this.poll_broken(context).map(Err);
        }
        if this.pipe.is_some() {
            this.progress.whole.store(true, Ordering::SeqCst);
            // Dropped, the reader sees the end.
            this.pipe = None;
            if let Some(start) = this.start.take() {
                this.call = Some(start());
            }
        }
        ready!(this.poll_answer(context))?;
        if this.written < this.size {
            return Poll::Ready(Err(failed("the file is shorter than it was")));
        }
        if this.progress.taken.load(Ordering::SeqCst) < this.written {
            // It says the file is there, and has not read it.
            return Poll::Ready(Err(stream_error(&bad_output().into(), &this.path)));
        }
        Poll::Ready(Ok(()))
    }
}

/// The plugin is told a name and a size, never a folder of this machine.
fn info_of(path: &Path, size: u64) -> SourceInfo {
    SourceInfo {
        name: path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default(),
        size,
        modified: None,
    }
}

fn start_write(
    vfs: &TreeVfs,
    wire: String,
    onto: Onto,
    source: Arc<dyn SourceReader>,
    abandoned: Arc<AtomicBool>,
) -> Call<()> {
    vfs.start(Urgency::Write, abandoned, move |store, asker| {
        Box::pin(async move {
            match onto {
                Onto::Mode(mode) => store.write(asker, &wire, mode, source).await,
                Onto::Version(version) => store
                    .write_version(asker, &wire, version.token(), source)
                    .await
                    .map_err(of_version),
            }
        })
    })
}

/// The source of a file kept first.
struct Kept {
    info: SourceInfo,
    file: tokio::sync::Mutex<tokio::fs::File>,
    /// Nobody waits for the file any more: the plugin is to take back what it sent.
    abandoned: Arc<AtomicBool>,
}

#[async_trait]
impl SourceReader for Kept {
    fn info(&self) -> SourceInfo {
        self.info.clone()
    }

    async fn read_at(&self, offset: u64, length: usize) -> io::Result<Vec<u8>> {
        if self.abandoned.load(Ordering::Relaxed) {
            return Err(io::Error::from(io::ErrorKind::BrokenPipe));
        }
        let left = self.info.size.saturating_sub(offset);
        let length = usize::try_from(left).map_or(length, |left| left.min(length));
        let mut bytes = vec![0_u8; length];
        let mut file = self.file.lock().await;
        file.seek(SeekFrom::Start(offset)).await?;
        file.read_exact(&mut bytes).await?;
        Ok(bytes)
    }
}

type HandOver = Pin<Box<dyn Future<Output = io::Result<()>> + Send>>;

/// The write stream of a file whose size nobody knows yet: kept in a temporary file without a
/// name, handed over whole on `shutdown`.
pub(super) struct Spool {
    file: Option<tokio::fs::File>,
    written: u64,
    vfs: TreeVfs,
    path: PathBuf,
    wire: String,
    onto: Onto,
    handing: Option<HandOver>,
}

impl Spool {
    pub(super) async fn new(
        vfs: TreeVfs,
        path: &Path,
        wire: String,
        onto: Onto,
    ) -> io::Result<Self> {
        let file = tokio::task::spawn_blocking(tempfile::tempfile)
            .await
            .log_panic("engine.tree_spool")
            .map_err(io::Error::other)??;
        Ok(Self {
            file: Some(tokio::fs::File::from_std(file)),
            written: 0,
            vfs,
            path: path.to_path_buf(),
            wire,
            onto,
            handing: None,
        })
    }

    fn hand_over(&mut self, mut file: tokio::fs::File) -> HandOver {
        let (vfs, wire, onto) = (self.vfs.clone(), self.wire.clone(), self.onto.clone());
        let (path, info) = (self.path.clone(), info_of(&self.path, self.written));
        Box::pin(async move {
            file.flush().await?;
            let abandoned = Arc::new(AtomicBool::new(false));
            let source = Arc::new(Kept {
                abandoned: Arc::clone(&abandoned),
                info,
                file: tokio::sync::Mutex::new(file),
            });
            start_write(&vfs, wire, onto, source, abandoned)
                .await
                .map_err(|failure| stream_error(&failure, &path))
        })
    }
}

fn shut() -> io::Error {
    io::Error::new(io::ErrorKind::BrokenPipe, "the file is written already")
}

impl AsyncWrite for Spool {
    fn poll_write(
        self: Pin<&mut Self>,
        context: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<io::Result<usize>> {
        let this = self.get_mut();
        let Some(file) = &mut this.file else {
            return Poll::Ready(Err(shut()));
        };
        let count = ready!(Pin::new(file).poll_write(context, bytes))?;
        this.written += count as u64;
        Poll::Ready(Ok(count))
    }

    fn poll_flush(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        match &mut self.get_mut().file {
            Some(file) => Pin::new(file).poll_flush(context),
            None => Poll::Ready(Ok(())),
        }
    }

    fn poll_shutdown(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        if let Some(file) = this.file.take() {
            this.handing = Some(this.hand_over(file));
        }
        let Some(handing) = &mut this.handing else {
            return Poll::Ready(Err(shut()));
        };
        let done = ready!(handing.as_mut().poll(context));
        this.handing = None;
        Poll::Ready(done)
    }
}

#[cfg(test)]
#[path = "write_tests.rs"]
mod tests;
