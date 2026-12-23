//! What a job hands to a packer plugin to write an archive (RC-120-40), without a runtime in
//! sight: the target it opened, the files to pack behind a reader each, the old archive to keep
//! entries of. The engine turns these into the plugin host's own.
//!
//! What a plugin wrote is not trusted: the job lists the new archive again through a fresh store
//! before it takes any archive's place.

use std::{
    io,
    sync::{Arc, atomic::AtomicBool},
    time::SystemTime,
};

use async_trait::async_trait;

use super::PluginFormat;

/// The format of an installed packer plugin and what the plugin does beside reading it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginFormatInfo {
    pub format: PluginFormat,
    /// The ending of its archives, without the dot.
    pub extension: String,
    /// It writes new archives.
    pub pack: bool,
    /// It adds entries to an archive.
    pub modify: bool,
    /// It deletes entries from one.
    pub delete: bool,
    /// The compression level changes what it writes (RC-130-05).
    pub level: bool,
}

/// A file a plugin reads while it writes: one to pack, or the old archive.
#[async_trait]
pub trait PluginSource: Send + Sync {
    /// Its name, without its folder.
    fn name(&self) -> &str;
    fn size(&self) -> u64;
    fn modified(&self) -> Option<SystemTime>;
    /// Up to `length` bytes from `offset`; fewer only at the end of the file.
    async fn read_at(&self, offset: u64, length: usize) -> io::Result<Vec<u8>>;
}

/// The files of one [`PluginChange::Pack`], opened as the plugin reaches them.
#[async_trait]
pub trait PluginSources: Send {
    /// The contents of the member at `index`.
    async fn open(&mut self, index: usize) -> io::Result<Arc<dyn PluginSource>>;
}

/// The new archive: a file the job opened, written at any offset.
#[async_trait]
pub trait PluginTarget: Send {
    async fn write_at(&mut self, offset: u64, bytes: &[u8]) -> io::Result<()>;
    /// Makes what was written durable.
    async fn sync(&mut self) -> io::Result<()>;
}

/// One entry to pack.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginMember {
    /// The name in the archive, `/`-separated.
    pub path: String,
    /// A folder; else a file.
    pub dir: bool,
    pub size: u64,
    pub modified: Option<SystemTime>,
    pub readonly: bool,
}

/// What a write makes of the old archive.
pub enum PluginChange {
    /// `members` packed at `level` (0 stores, 9 packs hardest), behind the entries of `base`
    /// when there is one.
    Pack {
        base: Option<Arc<dyn PluginSource>>,
        members: Vec<PluginMember>,
        sources: Box<dyn PluginSources>,
        level: u8,
    },
    /// `base` without the entries at `indices` of its listing.
    Delete {
        base: Arc<dyn PluginSource>,
        indices: Vec<u64>,
    },
}

/// One archive to write.
pub struct PluginWrite {
    pub change: PluginChange,
    pub target: Box<dyn PluginTarget>,
    /// The most bytes the new archive may take.
    pub target_limit: u64,
    /// Raised to stop the plugin.
    pub cancel: Arc<AtomicBool>,
}
