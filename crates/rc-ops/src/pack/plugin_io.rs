//! What a packer plugin reads and writes in a job (RC-120-40): the files to pack and the old
//! archive as sources read at any offset, the job's temporary file as the target.
//!
//! Every read and write waits while the job is paused and is given up once it is cancelled. A
//! failure of ours - a file gone, a full disk - is kept in [`Shared`] with its own error: the
//! plugin is only told that it failed, and what it makes of that decides nothing.

use std::{
    io::{self, SeekFrom},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::SystemTime,
};

use async_trait::async_trait;
use rc_vfs::{PluginSource, PluginSources, PluginTarget, ReadStream, Vfs, VfsError};
use tokio::{
    io::{AsyncReadExt as _, AsyncSeekExt as _, AsyncWriteExt as _},
    sync::watch,
};

use super::write::{Current, Grown, Member, MemberKind};
use crate::{
    OpsError, ReadGuard, control::Control, read_guard::admitted_by, recover::LockOrRecover as _,
    versions::SourceVersions,
};

/// Bytes skipped per read on a backend that cannot read from an offset.
const SKIP: u64 = 256 * 1024;

/// What the sources, the target and the job of one write share.
pub(super) struct Shared {
    control: Control,
    /// The first failure of ours.
    trouble: Mutex<Option<OpsError>>,
    /// Bytes read of the files to pack, for the progress.
    bytes: watch::Sender<u64>,
    pub(super) current: Current,
    pub(super) grown: Grown,
    /// Which version of each source goes in (RC-130-13).
    sources: SourceVersions,
}

impl Shared {
    pub(super) fn new(
        control: Control,
        bytes: watch::Sender<u64>,
        sources: SourceVersions,
    ) -> Arc<Self> {
        Arc::new(Self {
            control,
            trouble: Mutex::new(None),
            bytes,
            current: Current::default(),
            grown: Grown::default(),
            sources,
        })
    }

    /// The first failure of ours, if there was one.
    pub(super) fn trouble(&self) -> Option<OpsError> {
        self.trouble.lock_or_recover("pack.plugin_trouble").take()
    }

    /// Keeps `error` unless there is one; what the plugin is told instead.
    fn fail(&self, error: OpsError) -> io::Error {
        let told = io::Error::other(error.to_string());
        self.trouble
            .lock_or_recover("pack.plugin_trouble")
            .get_or_insert(error);
        told
    }

    async fn checkpoint(&self) -> io::Result<()> {
        self.control.checkpoint().await.map_err(|_| cancelled())
    }
}

fn cancelled() -> io::Error {
    io::Error::other("the job was cancelled")
}

/// A file the plugin reads: one to pack, or the old archive.
pub(super) struct Source {
    vfs: Arc<dyn Vfs>,
    path: PathBuf,
    name: String,
    size: u64,
    modified: Option<SystemTime>,
    /// A file to pack: its bytes are the progress, and it is watched for growth.
    packed: bool,
    shared: Arc<Shared>,
    reading: tokio::sync::Mutex<Reading>,
}

/// Where a source is being read.
#[derive(Default)]
struct Reading {
    /// The open stream and the offset it stands at.
    stream: Option<(u64, ReadStream)>,
    /// How far the file was read at all.
    seen: u64,
}

impl Source {
    /// The old archive at `path`, `size` bytes long.
    pub(super) fn archive(vfs: Arc<dyn Vfs>, path: &Path, size: u64, shared: Arc<Shared>) -> Self {
        Self {
            vfs,
            path: path.to_path_buf(),
            name: name_of(path),
            size,
            modified: None,
            packed: false,
            shared,
            reading: tokio::sync::Mutex::default(),
        }
    }

    async fn open_at(&self, offset: u64) -> Result<ReadStream, VfsError> {
        let (vfs, sources) = (self.vfs.as_ref(), &self.shared.sources);
        match sources.open(vfs, &self.path, offset).await {
            Err(VfsError::Unsupported { .. }) if offset > 0 => {}
            opened => return opened,
        }
        let mut stream = sources.open(vfs, &self.path, 0).await?;
        let mut skipped = tokio::io::sink();
        let mut left = offset;
        while left > 0 {
            let part = left.min(SKIP);
            let read = tokio::io::copy(&mut (&mut stream).take(part), &mut skipped)
                .await
                .map_err(|error| VfsError::from_io(error, &self.path))?;
            if read == 0 {
                break;
            }
            left -= read;
        }
        Ok(stream)
    }

    /// `length` bytes from `offset`, all of them within the file's counted size.
    async fn read(&self, offset: u64, length: usize) -> Result<Vec<u8>, OpsError> {
        let mut reading = self.reading.lock().await;
        let mut stream = match reading.stream.take() {
            Some((at, stream)) if at == offset => stream,
            _ => self.open_at(offset).await?,
        };
        let mut bytes = vec![0; length];
        let mut filled = 0;
        while filled < length {
            let read = stream
                .read(&mut bytes[filled..])
                .await
                .map_err(|error| OpsError::from_io(error, &self.path))?;
            if read == 0 {
                let short = io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "the file got shorter while it was packed",
                );
                return Err(OpsError::from_io(short, &self.path));
            }
            filled += read;
        }
        let end = offset + length as u64;
        if end > reading.seen {
            if self.packed {
                let more = end - reading.seen;
                self.shared.bytes.send_modify(|bytes| *bytes += more);
                // One byte past the counted size: the file grew since it was counted.
                if end == self.size
                    && stream
                        .read(&mut [0; 1])
                        .await
                        .map_err(|error| OpsError::from_io(error, &self.path))?
                        > 0
                {
                    self.shared.grown.push(self.path.clone());
                }
            }
            reading.seen = end;
        }
        if end < self.size {
            reading.stream = Some((end, stream));
        }
        Ok(bytes)
    }
}

fn name_of(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

#[async_trait]
impl PluginSource for Source {
    fn name(&self) -> &str {
        &self.name
    }

    fn size(&self) -> u64 {
        self.size
    }

    fn modified(&self) -> Option<SystemTime> {
        self.modified
    }

    async fn read_at(&self, offset: u64, length: usize) -> io::Result<Vec<u8>> {
        self.shared.checkpoint().await?;
        let left = usize::try_from(self.size.saturating_sub(offset)).unwrap_or(usize::MAX);
        let length = length.min(left);
        if length == 0 {
            return Ok(Vec::new());
        }
        self.shared
            .control
            .or_cancel(self.read(offset, length))
            .await
            .map_err(|_| cancelled())?
            .map_err(|error| self.shared.fail(error))
    }
}

/// The files of one `pack`, opened as the plugin reaches them.
pub(super) struct Sources {
    pub(super) vfs: Arc<dyn Vfs>,
    pub(super) members: Arc<Vec<Member>>,
    /// What an MCP job may not read: judged again as each file is opened (RC-080-42).
    pub(super) guard: Option<ReadGuard>,
    pub(super) shared: Arc<Shared>,
}

#[async_trait]
impl PluginSources for Sources {
    async fn open(&mut self, index: usize) -> io::Result<Arc<dyn PluginSource>> {
        self.shared.checkpoint().await?;
        let member = self
            .members
            .get(index)
            .filter(|member| member.kind == MemberKind::File)
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no file to pack"))?;
        if let Some(guard) = &self.guard {
            admitted_by(guard, &member.path)
                .await
                .map_err(|error| self.shared.fail(error))?;
        }
        self.shared.current.set(member, *self.shared.bytes.borrow());
        Ok(Arc::new(Source {
            vfs: Arc::clone(&self.vfs),
            path: member.path.clone(),
            name: name_of(&member.path),
            size: member.size,
            modified: member.modified,
            packed: true,
            shared: Arc::clone(&self.shared),
            reading: tokio::sync::Mutex::default(),
        }))
    }
}

/// The new archive under its temporary name.
pub(super) struct Target {
    file: tokio::fs::File,
    /// Where the next byte goes without a seek.
    at: u64,
    path: PathBuf,
    shared: Arc<Shared>,
}

impl Target {
    /// Creates `path`, which must not exist; `own`: for its owner alone until it takes another
    /// archive's rights and place.
    pub(super) async fn create(path: &Path, own: bool, shared: Arc<Shared>) -> io::Result<Self> {
        let mut options = tokio::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        if own {
            options.mode(0o600);
        }
        #[cfg(not(unix))]
        let _ = own;
        Ok(Self {
            file: options.open(path).await?,
            at: 0,
            path: path.to_path_buf(),
            shared,
        })
    }

    async fn write(&mut self, offset: u64, bytes: &[u8]) -> io::Result<()> {
        if offset != self.at {
            self.file.seek(SeekFrom::Start(offset)).await?;
        }
        self.file.write_all(bytes).await?;
        self.at = offset + bytes.len() as u64;
        Ok(())
    }
}

#[async_trait]
impl PluginTarget for Target {
    async fn write_at(&mut self, offset: u64, bytes: &[u8]) -> io::Result<()> {
        self.shared.checkpoint().await?;
        let written = self.write(offset, bytes).await;
        written.map_err(|error| self.shared.fail(OpsError::from_io(error, &self.path)))
    }

    async fn sync(&mut self) -> io::Result<()> {
        let synced = match self.file.flush().await {
            Ok(()) => self.file.sync_all().await,
            Err(error) => Err(error),
        };
        synced.map_err(|error| self.shared.fail(OpsError::from_io(error, &self.path)))
    }
}

#[cfg(test)]
#[path = "plugin_io_tests.rs"]
mod tests;
