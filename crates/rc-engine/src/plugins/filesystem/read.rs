//! A file of a plugin's tree as a stream, from any offset and with seeking (`docs/plugins.md`,
//! "Reading"): window by window, each one call of the plugin, so another call gets its turn
//! between two. The first windows are small - a viewer reads a file's head - and grow up to
//! [`MAX_WINDOW`] while the reading goes on in order; once half of one is read, the next is
//! fetched. At most two windows are held.
//!
//! Each window may come from another store, and the file may be replaced between two. So a reading
//! stays with the version it began with. Where the plugin knows the version of a file (RC-130-13) it
//! is asked for once, and every window - looked ahead or after a seek too - is a read of that
//! version or fails with `plugin_file_changed`. No size bounds such a reading, since a size looked up
//! may be another version's: it ends where the plugin has no byte more, asked for once more there.
//!
//! Where the plugin does not know it, every window is followed, in the same store, by a look at
//! the size and the modification time, and another version than the first one's ends the reading
//! the same way; the plugin is not asked for the version again. A file that fits into its first
//! window is one answer and needs none.

use std::{
    io::{self, SeekFrom},
    path::PathBuf,
    pin::Pin,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    task::{Context, Poll, ready},
};

use async_trait::async_trait;
use rc_plugin_api::filesystem::Entry;
use rc_plugin_host::{Asker, SinkWriter};
use rc_plugin_types::{Failure, FailureKind};
use rc_vfs::FileVersion;
use tokio::io::{AsyncRead, AsyncSeek, ReadBuf};

use super::{
    call::{Call, Refusal},
    errors::{bad_output, changed, of_version, stream_error},
    pool::Urgency,
    store::Store,
    vfs::TreeVfs,
};
use crate::recover::LockOrRecover as _;

/// The most bytes one call reads.
pub(super) const MAX_WINDOW: u64 = 16 * 1024 * 1024;
/// The first window, and the first after a seek.
const FIRST_WINDOW: u64 = 256 * 1024;

type Bytes = Arc<Mutex<Vec<u8>>>;

/// Where one window arrives: in order, no byte more than was asked for.
struct Window {
    bytes: Bytes,
    limit: u64,
    abandoned: Arc<AtomicBool>,
}

#[async_trait]
impl SinkWriter for Window {
    async fn write_at(&mut self, offset: u64, bytes: &[u8]) -> io::Result<()> {
        if self.abandoned.load(Ordering::Relaxed) {
            return Err(io::Error::from(io::ErrorKind::BrokenPipe));
        }
        let mut held = self.bytes.lock_or_recover("trees.window");
        let len = held.len() as u64;
        if offset != len || len + bytes.len() as u64 > self.limit {
            return Err(io::Error::from(io::ErrorKind::InvalidData));
        }
        held.extend_from_slice(bytes);
        Ok(())
    }
}

/// What tells one version of a file from another, as far as the plugin says it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Version {
    /// The plugin's own word for it.
    Known(FileVersion),
    /// The plugin was asked and does not know; how the file looks is not known yet.
    Unknown,
    /// How the file looks: one of the same size within the same second passes for it.
    Looks {
        size: Option<u64>,
        modified: Option<String>,
    },
}

impl Version {
    pub(super) fn of(entry: &Entry) -> Self {
        Self::Looks {
            size: entry.size,
            modified: entry.modified.clone(),
        }
    }
}

/// Which bytes a window reads.
enum Wanted<'a> {
    Now,
    Of(&'a FileVersion),
}

/// What one call read.
struct Piece {
    bytes: Vec<u8>,
    /// How many were asked for.
    length: u64,
    /// [`Version::Unknown`] when the file ended before that and nobody had looked at it.
    version: Version,
}

struct Fetch {
    from: u64,
    call: Call<Piece>,
}

/// One `read` of `length` bytes from `from`, whole or up to the end of what is `wanted`.
async fn read_window(
    store: &mut dyn Store,
    asker: &Arc<dyn Asker>,
    path: &str,
    wanted: Wanted<'_>,
    (from, length): (u64, u64),
    abandoned: &Arc<AtomicBool>,
) -> Result<Vec<u8>, Failure> {
    let bytes = Bytes::default();
    let window = Window {
        bytes: Arc::clone(&bytes),
        limit: length,
        abandoned: Arc::clone(abandoned),
    };
    let window = Box::new(window);
    let read = match wanted {
        Wanted::Now => store.read(asker, path, from, length, window).await?,
        Wanted::Of(version) => store
            .read_version(asker, path, version.token(), (from, length), window)
            .await
            .map_err(|failure| match failure.kind {
                // It was there when its version was asked for.
                FailureKind::NotFound => changed(),
                _ => of_version(failure),
            })?,
    };
    let bytes = std::mem::take(&mut *bytes.lock_or_recover("trees.window"));
    if bytes.len() as u64 == read {
        Ok(bytes)
    } else {
        Err(bad_output())
    }
}

async fn look(
    store: &mut dyn Store,
    asker: &Arc<dyn Asker>,
    path: &str,
) -> Result<Version, Failure> {
    match store.stat(asker, path).await {
        Ok(entry) => Ok(Version::of(&entry)),
        // It was there a moment ago.
        Err(failure) if failure.kind == FailureKind::NotFound => Err(changed()),
        Err(failure) => Err(failure),
    }
}

/// The window `length` bytes from `from` of `version`, the plugin's own word. A short one is the end
/// of that version only when the plugin has no byte behind it either.
async fn read_known(
    store: &mut dyn Store,
    asker: &Arc<dyn Asker>,
    path: &str,
    (from, length): (u64, u64),
    version: FileVersion,
    abandoned: &Arc<AtomicBool>,
) -> Result<Piece, Failure> {
    let wanted = Wanted::Of(&version);
    let bytes = read_window(store, asker, path, wanted, (from, length), abandoned).await?;
    let read = bytes.len() as u64;
    if read < length {
        let behind = (from.saturating_add(read), 1);
        let wanted = Wanted::Of(&version);
        let more = read_window(store, asker, path, wanted, behind, abandoned).await?;
        if !more.is_empty() {
            return Err(bad_output());
        }
    }
    Ok(Piece {
        bytes,
        length,
        version: Version::Known(version),
    })
}

/// Whether `version` is `size` bytes long, as a look at the file said: its last byte is there and
/// none behind it. A look may have seen another version.
pub(super) async fn ends_at(
    store: &mut dyn Store,
    asker: &Arc<dyn Asker>,
    path: &str,
    version: &FileVersion,
    size: u64,
) -> Result<(), Failure> {
    let last = (size.saturating_sub(1), 1 + size.min(1));
    let wanted = Wanted::Of(version);
    let tail = read_window(store, asker, path, wanted, last, &Arc::default()).await?;
    if tail.len() as u64 == size.min(1) {
        Ok(())
    } else {
        Err(changed())
    }
}

/// The window `length` bytes from `from` of the version `known`. Without one the plugin is asked for
/// it first. One it does not know is told by its looks: the window is read once more after the first
/// look, unless the file ends in it, since what was read before cannot be told apart.
async fn read_piece(
    store: &mut dyn Store,
    asker: &Arc<dyn Asker>,
    path: &str,
    (from, mut length): (u64, u64),
    known: Option<Version>,
    abandoned: &Arc<AtomicBool>,
) -> Result<Piece, Failure> {
    let known = match known {
        Some(Version::Known(version)) => {
            return read_known(store, asker, path, (from, length), version, abandoned).await;
        }
        Some(Version::Looks { size, modified }) => Version::Looks { size, modified },
        asked => {
            if asked.is_none()
                && let Some(token) = store.stat_version(asker, path).await?
            {
                let version = FileVersion::new(&token);
                return read_known(store, asker, path, (from, length), version, abandoned).await;
            }
            let window = (from, length);
            let bytes = read_window(store, asker, path, Wanted::Now, window, abandoned).await?;
            if (bytes.len() as u64) < length {
                return Ok(Piece {
                    bytes,
                    length,
                    version: Version::Unknown,
                });
            }
            length *= 2;
            look(store, asker, path).await?
        }
    };
    let window = (from, length);
    let bytes = read_window(store, asker, path, Wanted::Now, window, abandoned).await?;
    if look(store, asker, path).await? != known {
        return Err(changed());
    }
    // An answer that ends early is not the end of the file.
    let size = match &known {
        Version::Looks { size, .. } => *size,
        Version::Known(_) | Version::Unknown => None,
    };
    let wanted = size.map_or(0, |size| size.saturating_sub(from));
    if (bytes.len() as u64) < wanted.min(length) {
        return Err(bad_output());
    }
    Ok(Piece {
        bytes,
        length,
        version: known,
    })
}

pub(super) struct WindowReader {
    vfs: TreeVfs,
    path: PathBuf,
    wire: String,
    /// The next byte to hand out.
    at: u64,
    window: Vec<u8>,
    /// Where `window` starts in the file.
    start: u64,
    /// Where the file ends, as far as known.
    end: Option<u64>,
    /// The version read, once it was looked at.
    version: Option<Version>,
    next: Option<Fetch>,
    step: u64,
}

impl WindowReader {
    /// The file `path`, `wire` to the plugin, from `at`; `version` and the `end` it has where they
    /// are known.
    pub(super) fn new(
        vfs: TreeVfs,
        path: PathBuf,
        wire: String,
        at: u64,
        version: Option<Version>,
        end: Option<u64>,
    ) -> Self {
        Self {
            vfs,
            path,
            wire,
            at,
            window: Vec::new(),
            start: at,
            end,
            version,
            next: None,
            step: FIRST_WINDOW,
        }
    }

    /// Waits for the first window, so a file that cannot be read fails to open.
    pub(super) async fn first(mut self) -> io::Result<Self> {
        std::future::poll_fn(|context| self.poll_window(context)).await?;
        Ok(self)
    }

    /// The bytes held from `at` on.
    fn held(&self) -> &[u8] {
        let from = self
            .at
            .checked_sub(self.start)
            .and_then(|from| usize::try_from(from).ok());
        from.and_then(|from| self.window.get(from..))
            .unwrap_or_default()
    }

    fn at_end(&self) -> bool {
        self.end.is_some_and(|end| self.at >= end)
    }

    fn fetch(&self, from: u64) -> Fetch {
        let left = self.end.map_or(u64::MAX, |end| end.saturating_sub(from));
        let length = self.step.min(left);
        let abandoned = Arc::new(AtomicBool::new(false));
        let (path, version) = (self.wire.clone(), self.version.clone());
        let stopped = Arc::clone(&abandoned);
        let call = self
            .vfs
            .start(Urgency::Transfer, abandoned, move |store, asker| {
                Box::pin(async move {
                    read_piece(store, asker, &path, (from, length), version, &stopped).await
                })
            });
        Fetch { from, call }
    }

    /// Ready once there are bytes at `at`, or none to come.
    fn poll_window(&mut self, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        loop {
            if !self.held().is_empty() || self.at_end() {
                return Poll::Ready(Ok(()));
            }
            if self.next.as_ref().is_none_or(|next| next.from != self.at) {
                // A window fetched ahead for another place is let go.
                if self.at != self.start + self.window.len() as u64 {
                    self.step = FIRST_WINDOW;
                }
                self.next = Some(self.fetch(self.at));
            }
            let Some(next) = &mut self.next else {
                continue;
            };
            let answer: Result<Piece, Refusal> = ready!(Pin::new(&mut next.call).poll(context));
            let from = next.from;
            self.next = None;
            let piece = answer.map_err(|failure| stream_error(&failure, &self.path))?;
            if (piece.bytes.len() as u64) < piece.length {
                self.end = Some(from + piece.bytes.len() as u64);
            }
            if matches!(self.version, None | Some(Version::Unknown)) {
                self.version = Some(piece.version);
            }
            self.start = from;
            self.window = piece.bytes;
            self.step = (self.step * 2).min(MAX_WINDOW);
        }
    }

    /// Fetches the window behind this one once half of it is read.
    fn look_ahead(&mut self) {
        let from = self.start + self.window.len() as u64;
        let more = self.end.is_none_or(|end| from < end);
        if more && self.next.is_none() && self.held().len() * 2 < self.window.len() {
            self.next = Some(self.fetch(from));
        }
    }
}

impl AsyncRead for WindowReader {
    fn poll_read(
        self: Pin<&mut Self>,
        context: &mut Context<'_>,
        out: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        if out.remaining() == 0 {
            return Poll::Ready(Ok(()));
        }
        ready!(this.poll_window(context))?;
        let held = this.held();
        let count = held.len().min(out.remaining());
        out.put_slice(&held[..count]);
        this.at += count as u64;
        if count > 0 {
            this.look_ahead();
        }
        Poll::Ready(Ok(()))
    }
}

impl AsyncSeek for WindowReader {
    fn start_seek(self: Pin<&mut Self>, to: SeekFrom) -> io::Result<()> {
        let this = self.get_mut();
        let target = match to {
            SeekFrom::Start(at) => Some(at),
            SeekFrom::Current(by) => this.at.checked_add_signed(by),
            SeekFrom::End(by) => this.end.and_then(|end| end.checked_add_signed(by)),
        };
        this.at = target.ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
        Ok(())
    }

    fn poll_complete(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<u64>> {
        Poll::Ready(Ok(self.at))
    }
}
