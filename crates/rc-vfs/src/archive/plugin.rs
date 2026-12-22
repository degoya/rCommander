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
//! (`session.rs`): the plugin lists once and extracts entry after entry (`plugin/read.rs`), a run
//! of them in one walk where the archive unpacks only in its own order (`plugin/run.rs`).
//!
//! Writing (`plugin/write.rs`) is the jobs' of `rc-ops`: this backend only names what they hand
//! to a [`PluginPackers`] and lists the result back ([`super::ArchiveFs::plugin_items`]).

mod read;
mod run;
mod write;

use std::{fmt, io, path::Path, sync::Arc, time::SystemTime};

use async_trait::async_trait;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

pub(super) use self::read::Desk;
pub use self::{
    read::{PluginEntryOut, PluginItem},
    write::{
        PluginChange, PluginFormatInfo, PluginMember, PluginSource, PluginSources, PluginTarget,
        PluginWrite,
    },
};
use super::{ArchiveFormat, ArchiveLimits, ArchivePassword, ArchiveSettings, detect_format_within};
use crate::{Result, Vfs, VfsError};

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
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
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
    /// Whether the entries unpack only in the archive's own order, so each [`Self::extract`]
    /// walks to its entry anew: such an archive is read in runs ([`Self::extract_run`]).
    fn sequential(&self) -> bool {
        false
    }
    /// Writes the entries at `indices` (ascending) in one walk, each into what `outs` opens for
    /// it. An entry that fails is told to `outs`; the error is the whole run's.
    async fn extract_run(
        &mut self,
        _indices: &[u64],
        _outs: Box<dyn PluginEntryOuts>,
    ) -> Result<()> {
        Err(VfsError::Unsupported {
            path: std::path::PathBuf::new(),
            operation: "unpacking a run of entries",
        })
    }
}

/// Where the entries of one [`PluginArchive::extract_run`] go.
#[async_trait]
pub trait PluginEntryOuts: Send {
    /// The target of the entry at `index`, which its listing states as `size` bytes.
    async fn open(&mut self, index: u64, size: u64) -> io::Result<PluginEntryOut>;
    /// The entry went out whole.
    async fn finish(&mut self, index: u64);
    /// The entry failed: whoever reads it is told.
    async fn discard(&mut self, index: u64);
}

/// Who opens and writes the archives of plugin formats: the engine, over the installed packer
/// plugins.
#[async_trait]
pub trait PluginPackers: Send + Sync {
    /// The format of the installed plugin whose manifest claims the file `archive` on `outer`
    /// (its name, its first bytes, its size); `None` when none does. Asked only after no
    /// built-in format claimed the file.
    async fn claims(&self, outer: &Arc<dyn Vfs>, archive: &Path) -> Result<Option<PluginFormat>>;

    /// Opens `archive` on `outer` with the plugin of `format`, to list at most
    /// `limits.max_entries` entries. A missing or wrong `password` is `password_required` or
    /// `password_wrong`.
    async fn open(
        &self,
        format: PluginFormat,
        outer: Arc<dyn Vfs>,
        archive: &Path,
        password: Option<&ArchivePassword>,
        limits: &ArchiveLimits,
    ) -> Result<Box<dyn PluginArchive>>;

    /// The formats of the installed plugins with what each does beside reading.
    async fn formats(&self) -> Vec<PluginFormatInfo> {
        Vec::new()
    }

    /// Writes a new archive with the plugin of `format`; answers the bytes that reached the
    /// target. `archive` is the archive's place, for the error only.
    async fn write(
        &self,
        _format: PluginFormat,
        archive: &Path,
        _write: PluginWrite,
    ) -> Result<u64> {
        Err(VfsError::Unsupported {
            path: archive.to_path_buf(),
            operation: "writing an archive of a plugin's format",
        })
    }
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

fn no_plugin(path: &Path) -> VfsError {
    VfsError::Unsupported {
        path: path.to_path_buf(),
        operation: "reading an archive of a plugin's format without its plugin",
    }
}

#[cfg(test)]
#[path = "plugin_tests.rs"]
mod tests;
