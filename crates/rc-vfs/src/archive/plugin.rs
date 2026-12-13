//! An archive format a packer plugin reads (RC-120-40): the plugin answers the listing and the
//! bytes of an entry; everything decided about them is this backend's, as for zip and 7z.
//!
//! The backend does not know plugins: it asks a [`PluginPackers`] - the engine's, over the
//! plugin host - to open the archive file, and gets a [`PluginArchive`] it lists and extracts
//! from. What comes back is untrusted twice over, the plugin and the archive it read: the
//! listing goes through the same [`Budget`] and the same tree (`tree.rs`, `safety.rs`) as a
//! built-in format's, so a name that climbs out, an absolute or drive path, a reserved name, a
//! duplicate, an entry count or sizes over the limits are handled by the code that handles them
//! for a zip, and an entry's stream is held to the size its listing stated.
//!
//! The opened archive stays with the backend between reads, as a reading session does
//! (`session.rs`): the plugin lists once and extracts entry after entry.

use std::{
    fmt, io,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::SystemTime,
};

use async_trait::async_trait;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::{
    ArchiveFormat, ArchiveFs, ArchiveLimits, ArchivePassword, ArchiveSettings,
    cache::Stamp,
    detect_format_within,
    pipe::{self, CHUNK, PipeWriter},
    read::readable,
    safety::Budget,
    tree::{Node, RawEntry, RawKind},
};
use crate::{ReadStream, Result, Vfs, VfsError};

/// The longest name of a plugin's format.
const MAX_FORMAT_BYTES: usize = 16;

/// The name of a format a packer plugin reads (`[packer] format` of its manifest): 2 to 16
/// characters of `a-z`, `0-9` and `_`.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct PluginFormat([u8; MAX_FORMAT_BYTES]);

impl PluginFormat {
    /// The format named `name`; `None` for a name no manifest may state.
    #[must_use]
    pub fn new(name: &str) -> Option<Self> {
        let valid = (2..=MAX_FORMAT_BYTES).contains(&name.len())
            && name
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_');
        if !valid {
            return None;
        }
        let mut bytes = [0; MAX_FORMAT_BYTES];
        bytes[..name.len()].copy_from_slice(name.as_bytes());
        Some(Self(bytes))
    }

    /// The name.
    #[must_use]
    pub fn as_str(&self) -> &str {
        let end = self
            .0
            .iter()
            .position(|byte| *byte == 0)
            .unwrap_or(MAX_FORMAT_BYTES);
        std::str::from_utf8(&self.0[..end]).unwrap_or_default()
    }
}

impl fmt::Debug for PluginFormat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "PluginFormat({})", self.as_str())
    }
}

impl Serialize for PluginFormat {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for PluginFormat {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        let name = String::deserialize(deserializer)?;
        Self::new(&name).ok_or_else(|| serde::de::Error::custom("not a plugin format's name"))
    }
}

/// What kind of entry a plugin listed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PluginEntryKind {
    File,
    Dir,
    Link,
}

/// One entry as a plugin listed it; its position in the whole listing is its index.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginEntry {
    /// The folder inside the archive, `/`-separated, empty at the top.
    pub folder: String,
    pub name: String,
    pub kind: PluginEntryKind,
    /// The size of a file; one without is listed and never read.
    pub size: Option<u64>,
    pub packed: Option<u64>,
    pub modified: Option<SystemTime>,
    pub readonly: bool,
    pub hidden: bool,
    pub encrypted: bool,
}

/// An archive a plugin opened.
#[async_trait]
pub trait PluginArchive: Send {
    /// The next entries of the listing, in its order; empty at the end.
    async fn list(&mut self) -> Result<Vec<PluginEntry>>;
    /// Writes the entry at `index` of the listing into `out`, whole.
    async fn extract(&mut self, index: u64, out: PluginEntryOut) -> Result<()>;
}

/// Who opens the archives of plugin formats: the engine, over the installed packer plugins.
#[async_trait]
pub trait PluginPackers: Send + Sync {
    /// Opens `archive` on `outer` with the plugin of `format`, to list at most
    /// `limits.max_entries` entries. A missing or wrong `password` is `password_required` or
    /// `password_wrong`.
    /// The format of the installed plugin whose manifest claims the file `archive` on `outer`
    /// (its name, its first bytes, its size); `None` when none does. Asked only after no
    /// built-in format claimed the file.
    async fn claims(&self, outer: &Arc<dyn Vfs>, archive: &Path) -> Result<Option<PluginFormat>>;

    async fn open(
        &self,
        format: PluginFormat,
        outer: Arc<dyn Vfs>,
        archive: &Path,
        password: Option<&ArchivePassword>,
        limits: &ArchiveLimits,
    ) -> Result<Box<dyn PluginArchive>>;
}

/// The format of the file at `path` on `vfs`: a built-in one from its first bytes
/// ([`detect_format_within`]), else the one of the packer plugin `settings` names that claims
/// it. Built-in formats come first, so no plugin stands in for a zip.
///
/// # Errors
///
/// The file cannot be read, or its xz header asks for too much memory.
pub async fn detect_format_with(
    vfs: &Arc<dyn Vfs>,
    path: &Path,
    settings: &ArchiveSettings,
) -> Result<Option<ArchiveFormat>> {
    if let Some(format) = detect_format_within(vfs, path, settings.limits).await? {
        return Ok(Some(format));
    }
    let Some(packers) = &settings.plugins.0 else {
        return Ok(None);
    };
    let claimed = packers.claims(vfs, path).await?;
    Ok(claimed.map(|format| ArchiveFormat::Plugin { format }))
}

/// The [`PluginPackers`] of [`super::ArchiveSettings`]: none by default, and never part of
/// stored settings. Two are equal when they are the same object.
#[derive(Clone, Default)]
pub struct PluginSlot(pub Option<Arc<dyn PluginPackers>>);

impl fmt::Debug for PluginSlot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(if self.0.is_some() {
            "PluginSlot(set)"
        } else {
            "PluginSlot(none)"
        })
    }
}

impl PartialEq for PluginSlot {
    fn eq(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (None, None) => true,
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }
}

impl Eq for PluginSlot {}

/// Where the bytes of one entry go: the stream a caller reads. An entry streams, so it is
/// written in order, and never beyond the size its listing stated.
#[derive(Clone)]
pub struct PluginEntryOut(Arc<Out>);

struct Out {
    writer: PipeWriter,
    size: u64,
    sent: AtomicU64,
}

impl PluginEntryOut {
    /// Appends `bytes`, which start at `offset` of the entry.
    ///
    /// # Errors
    ///
    /// `offset` is not where the last write ended, the entry would pass its listed size, or the
    /// reader went away (`BrokenPipe`).
    pub async fn write_at(&self, offset: u64, bytes: &[u8]) -> io::Result<()> {
        let sent = self.0.sent.load(Ordering::Relaxed);
        if offset != sent {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "an archive entry read as a stream is written in order",
            ));
        }
        let end = sent.saturating_add(bytes.len() as u64);
        if end > self.0.size {
            return Err(io::Error::other("entry larger than its stated size"));
        }
        for chunk in bytes.chunks(CHUNK) {
            if !self.0.writer.send_async(chunk.to_vec()).await {
                return Err(io::Error::new(
                    io::ErrorKind::BrokenPipe,
                    "the reader of the archive entry went away",
                ));
            }
        }
        self.0.sent.store(end, Ordering::Relaxed);
        Ok(())
    }

    /// Whether every byte of the entry went out.
    fn complete(&self) -> bool {
        self.0.sent.load(Ordering::Relaxed) == self.0.size
    }
}

/// The archive a plugin opened, kept between two reads with the state of the archive file it
/// was opened from.
type Parked = Option<(Stamp, Box<dyn PluginArchive>)>;

/// The plugin side of one [`ArchiveFs`].
#[derive(Default)]
pub(super) struct Desk {
    parked: Arc<tokio::sync::Mutex<Parked>>,
}

impl Desk {
    /// Lets go of the opened archive, and with it of the archive file.
    pub(super) fn close(&self) {
        if let Ok(mut parked) = self.parked.try_lock() {
            *parked = None;
        }
    }
}

fn no_plugin(path: &Path) -> VfsError {
    VfsError::Unsupported {
        path: path.to_path_buf(),
        operation: "reading an archive of a plugin's format without its plugin",
    }
}

impl ArchiveFs {
    async fn plugin_open(&self, format: PluginFormat) -> Result<Box<dyn PluginArchive>> {
        let Some(packers) = &self.settings.plugins.0 else {
            return Err(no_plugin(&self.archive));
        };
        packers
            .open(
                format,
                Arc::clone(&self.outer),
                &self.archive,
                self.password.as_ref(),
                &self.settings.limits,
            )
            .await
    }

    /// The whole listing of the archive as the plugin of `format` answers it, within the limits;
    /// the opened archive is kept for the reads that follow.
    pub(super) async fn plugin_scan(
        &self,
        format: PluginFormat,
        stamp: Stamp,
    ) -> Result<Vec<RawEntry>> {
        let mut opened = self.plugin_open(format).await?;
        let raws = listing(
            &mut *opened,
            &self.settings.limits,
            &self.archive,
            stamp.size,
        )
        .await?;
        *self.plugin.parked.lock().await = Some((stamp, opened));
        Ok(raws)
    }

    /// The stream of the file at `node`, extracted by the plugin of `format`.
    pub(super) async fn plugin_read(
        &self,
        format: PluginFormat,
        stamp: Stamp,
        node: &Node,
        path: &Path,
    ) -> Result<ReadStream> {
        let (index, size) = readable(node, path, &self.settings.limits, self.password.is_some())?;
        let kept = self.plugin.parked.lock().await.take();
        let mut opened = match kept {
            Some((at, opened)) if at == stamp => opened,
            _ => {
                // The listing again: a plugin extracts by the index of its own listing, and the
                // host holds each entry to the size that listing stated.
                let mut opened = self.plugin_open(format).await?;
                listing(
                    &mut *opened,
                    &self.settings.limits,
                    &self.archive,
                    stamp.size,
                )
                .await?;
                opened
            }
        };
        let (writer, reader) = pipe::pair(size);
        let out = PluginEntryOut(Arc::new(Out {
            writer,
            size,
            sent: AtomicU64::new(0),
        }));
        let parked = Arc::clone(&self.plugin.parked);
        let entry = path.to_path_buf();
        tokio::spawn(async move {
            let outcome = opened.extract(index, out.clone()).await;
            match outcome {
                Ok(()) if out.complete() => {
                    // The archive is offered to the next read before this one's stream ends: a
                    // caller reading entry after entry finds it there.
                    {
                        let mut parked = parked.lock().await;
                        if parked.is_none() {
                            *parked = Some((stamp, opened));
                        }
                    }
                    drop(out);
                }
                Ok(()) => {
                    let short = VfsError::ArchiveDamaged {
                        path: entry,
                        reason: "entry shorter than its stated size".to_owned(),
                    };
                    out.0.writer.fail_async(short).await;
                }
                Err(error) => out.0.writer.fail_async(error).await,
            }
        });
        pipe::opened(reader, path).await
    }
}

/// Every entry `opened` lists, admitted one by one against `limits` as a built-in format's are.
async fn listing(
    opened: &mut dyn PluginArchive,
    limits: &ArchiveLimits,
    path: &Path,
    archive_len: u64,
) -> Result<Vec<RawEntry>> {
    let mut budget = Budget::new(limits, path).of_archive(Some(archive_len));
    let mut raws = Vec::new();
    loop {
        let batch = opened.list().await?;
        if batch.is_empty() {
            return Ok(raws);
        }
        for entry in batch {
            let raw = raw_entry(entry, raws.len() as u64);
            budget.admit(raw.size, raw.packed)?;
            raws.push(raw);
        }
    }
}

/// A listed entry as the tree takes it: its name is the folder and the name joined, cleaned
/// there like every stored name.
fn raw_entry(entry: PluginEntry, index: u64) -> RawEntry {
    let name = if entry.folder.is_empty() {
        entry.name
    } else {
        format!("{}/{}", entry.folder, entry.name)
    };
    let kind = match (entry.kind, entry.size) {
        (PluginEntryKind::Dir, _) => RawKind::Dir,
        // Shown, never followed; the contract hands over no target.
        (PluginEntryKind::Link, _) => RawKind::Symlink(String::new()),
        (PluginEntryKind::File, Some(_)) => RawKind::File,
        // A file without a size cannot be held to one: listed, not read.
        (PluginEntryKind::File, None) => RawKind::Other,
    };
    let size = match kind {
        RawKind::File => entry.size.unwrap_or(0),
        _ => 0,
    };
    RawEntry {
        size,
        packed: entry.packed,
        modified: entry.modified,
        readonly: entry.readonly,
        hidden: entry.hidden,
        encrypted: entry.encrypted,
        ..RawEntry::new(name, kind, index)
    }
}

#[cfg(test)]
#[path = "plugin_tests.rs"]
mod tests;
