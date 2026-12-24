//! Reading a plugin's archive: its listing under the limits, and the stream of one entry.

use std::{
    io,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::SystemTime,
};

use super::{
    PluginArchive, PluginEntry, PluginEntryKind, PluginFormat, no_plugin,
    run::{Offers, Run},
};
use crate::archive::{
    ArchiveFormat, ArchiveFs, ArchiveLimits,
    cache::Stamp,
    pipe::{self, CHUNK, PipeWriter},
    read::readable,
    safety::Budget,
    tree::{Node, RawEntry, RawKind},
};
use crate::{ReadStream, Result, VfsError};

/// Where the bytes of one entry go: the stream a caller reads. An entry streams, so it is
/// written in order, and never beyond the size its listing stated.
#[derive(Clone)]
pub struct PluginEntryOut(Arc<Out>);

struct Out {
    /// `None` for an entry of a run nobody reads: its bytes go nowhere.
    writer: Option<PipeWriter>,
    size: u64,
    sent: AtomicU64,
    /// The run the entry is part of: a reader that went away does not end the run while others
    /// may still ask for its entries.
    run: Option<Offers>,
}

impl PluginEntryOut {
    fn new(writer: PipeWriter, size: u64) -> Self {
        Self::of(Some(writer), size, None)
    }

    pub(super) fn of(writer: Option<PipeWriter>, size: u64, run: Option<Offers>) -> Self {
        Self(Arc::new(Out {
            writer,
            size,
            sent: AtomicU64::new(0),
            run,
        }))
    }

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
            let taken = match &self.0.writer {
                Some(writer) => writer.send_async(chunk.to_vec()).await,
                None => false,
            };
            if !taken && !self.0.run.as_ref().is_some_and(Offers::wanted) {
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

    /// Ends the stream with an error.
    pub(super) async fn fail(&self, error: VfsError) {
        if let Some(writer) = &self.0.writer {
            writer.fail_async(error).await;
        }
    }
}

/// One entry as a plugin's archive lists it, names as they are stored: what a job compares an
/// archive by (RC-120-40).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginItem {
    /// Its position in the listing.
    pub index: u64,
    /// The folder and the name joined, `/`-separated.
    pub name: String,
    pub kind: PluginEntryKind,
    /// The size of a file; `None` for one whose size the plugin does not state, and for the
    /// other kinds.
    pub size: Option<u64>,
    pub packed: Option<u64>,
    pub modified: Option<SystemTime>,
    pub encrypted: bool,
}

/// The archive a plugin opened, kept between two reads with the state of the archive file it
/// was opened from.
type Parked = Option<(Stamp, Box<dyn PluginArchive>)>;

/// The plugin side of one [`ArchiveFs`].
#[derive(Default)]
pub(in crate::archive) struct Desk {
    parked: Arc<tokio::sync::Mutex<Parked>>,
    /// The walk through a sequential archive that is under way (`run.rs`).
    pub(super) run: tokio::sync::Mutex<Option<Run>>,
    /// The entries a job is going to read, ascending ([`ArchiveFs::expect_reads`]).
    pub(super) expected: std::sync::Mutex<Vec<u64>>,
}

impl Desk {
    /// Lets go of the opened archive, and with it of the archive file.
    pub(in crate::archive) fn close(&self) {
        if let Ok(mut run) = self.run.try_lock() {
            *run = None;
        }
        if let Ok(mut parked) = self.parked.try_lock() {
            *parked = None;
        }
    }

    pub(super) fn place(&self) -> Place {
        Place(Arc::clone(&self.parked))
    }
}

/// Where an archive waits for the next read, for the task that is still using it.
pub(super) struct Place(Arc<tokio::sync::Mutex<Parked>>);

impl Place {
    /// Offers `opened` to the next read; one that is there already stays.
    pub(super) async fn park(&self, stamp: Stamp, opened: Box<dyn PluginArchive>) {
        let mut parked = self.0.lock().await;
        if parked.is_none() {
            *parked = Some((stamp, opened));
        }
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
    pub(in crate::archive) async fn plugin_scan(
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

    /// The archive opened and listed: the one kept from the last read, else opened now.
    pub(super) async fn plugin_opened(
        &self,
        format: PluginFormat,
        stamp: Stamp,
    ) -> Result<Box<dyn PluginArchive>> {
        let kept = self.plugin.parked.lock().await.take();
        if let Some((_, opened)) = kept.filter(|(at, _)| *at == stamp) {
            return Ok(opened);
        }
        // The listing again: a plugin extracts by the index of its own listing, and the host
        // holds each entry to the size that listing stated.
        let mut opened = self.plugin_open(format).await?;
        listing(
            &mut *opened,
            &self.settings.limits,
            &self.archive,
            stamp.size,
        )
        .await?;
        Ok(opened)
    }

    /// The stream of the file at `node`, extracted by the plugin of `format`.
    pub(in crate::archive) async fn plugin_read(
        &self,
        format: PluginFormat,
        stamp: Stamp,
        node: &Node,
        path: &Path,
    ) -> Result<ReadStream> {
        let (index, size) = readable(node, path, &self.settings.limits, self.password.is_some())?;
        // An encrypted entry is read by itself: its own error says what is wrong with the
        // password.
        if node.info.encrypted {
            // The plugin serves one call at a time: a walk under way ends first.
            self.plugin_end_run().await;
        } else if let Some(reader) = self.plugin_from_run(format, stamp, index).await {
            return pipe::opened(reader, path).await;
        }
        self.plugin_entry(format, stamp, (index, size), path).await
    }

    /// The stream of the entry at `index` stating `size` bytes, in an extraction of its own.
    async fn plugin_entry(
        &self,
        format: PluginFormat,
        stamp: Stamp,
        (index, size): (u64, u64),
        path: &Path,
    ) -> Result<ReadStream> {
        let mut opened = self.plugin_opened(format, stamp).await?;
        let (writer, reader) = pipe::pair(size);
        let out = PluginEntryOut::new(writer, size);
        let place = self.plugin.place();
        let entry = path.to_path_buf();
        tokio::spawn(async move {
            let outcome = opened.extract(index, out.clone()).await;
            match outcome {
                Ok(()) if out.complete() => {
                    // The archive is offered to the next read before this one's stream ends: a
                    // caller reading entry after entry finds it there.
                    place.park(stamp, opened).await;
                    drop(out);
                }
                Ok(()) => {
                    let short = VfsError::ArchiveDamaged {
                        path: entry,
                        reason: "entry shorter than its stated size".to_owned(),
                    };
                    out.fail(short).await;
                }
                Err(error) => out.fail(error).await,
            }
        });
        pipe::opened(reader, path).await
    }

    /// The format and the state of the archive file, for a plugin's archive only.
    async fn plugin_state(&self) -> Result<(PluginFormat, Stamp)> {
        let ArchiveFormat::Plugin { format } = self.format else {
            return Err(VfsError::Unsupported {
                path: self.archive.clone(),
                operation: "listing a built-in format through a plugin",
            });
        };
        let file = self.outer.stat(&self.archive).await?;
        let stamp = Stamp {
            size: file.size,
            modified: file.modified,
        };
        Ok((format, stamp))
    }

    /// Every entry of a plugin's archive as it is stored, listed now by a freshly opened store
    /// within the limits: two entries of one name are two items, no name is cleaned.
    ///
    /// # Errors
    ///
    /// The archive cannot be read, passes a limit, or is of a built-in format (`unsupported`).
    pub async fn plugin_items(&self) -> Result<Vec<PluginItem>> {
        let (format, stamp) = self.plugin_state().await?;
        let raws = self.plugin_scan(format, stamp).await?;
        Ok(raws.into_iter().map(item).collect())
    }

    /// The contents of `item`, a file [`Self::plugin_items`] listed.
    ///
    /// # Errors
    ///
    /// As `open_read`.
    pub async fn read_plugin_item(&self, item: &PluginItem) -> Result<ReadStream> {
        let (format, stamp) = self.plugin_state().await?;
        let path = Path::new(&item.name);
        let Some(size) = item.size else {
            return Err(VfsError::Unsupported {
                path: path.to_path_buf(),
                operation: "reading this kind of archive entry",
            });
        };
        self.settings.limits.check_entry(size, item.packed, path)?;
        if let Some(reader) = self.plugin_from_run(format, stamp, item.index).await {
            return pipe::opened(reader, path).await;
        }
        self.plugin_entry(format, stamp, (item.index, size), path)
            .await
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
            budget.admit_name(&raw)?;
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

/// What [`raw_entry`] made of a listed entry, as a job sees it.
fn item(raw: RawEntry) -> PluginItem {
    PluginItem {
        index: raw.index,
        kind: match raw.kind {
            RawKind::Dir => PluginEntryKind::Dir,
            RawKind::Symlink(_) => PluginEntryKind::Link,
            RawKind::File | RawKind::Other => PluginEntryKind::File,
        },
        size: (raw.kind == RawKind::File).then_some(raw.size),
        name: raw.name,
        packed: raw.packed,
        modified: raw.modified,
        encrypted: raw.encrypted,
    }
}
