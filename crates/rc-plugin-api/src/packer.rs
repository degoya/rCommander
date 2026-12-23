//! The native side of the `packer-plugin` world (RC-120-40): the records of `interface packer`
//! and the [`Packer`] trait an archive format's logic implements against a [`PackerHost`].
//!
//! A packer plugin reads an archive format rCommander has not built in (cpio, ISO, CAB): `open`
//! on the archive file, `list` in batches, `extract` of the entries asked for, each into a sink
//! the host opens for it (`entry-sinks`) - the plugin never names a target. With the manifest's
//! `features` it also writes: `pack` a new archive from files the host opens one at a time
//! (`pack-sources`), `delete` an archive without some of its entries. Every name and size a plugin
//! answers is untrusted: the host cleans the names and holds the sizes to the archive limits with
//! the code the built-in formats go through (`docs/plugins.md`, "Packer (WCX)").

use serde::{Deserialize, Serialize};

use crate::{Failure, Sink, Source, SourceInfo};

/// The most entries one `list` call may answer; a longer batch is refused as a whole.
pub const MAX_LIST_BATCH: usize = 4096;

/// The most `pack-sources` a running `pack` may hold open at once.
pub const MAX_OPEN_PACK_SOURCES: usize = 16;

/// The highest `pack-options.level`; 0 stores.
pub const MAX_LEVEL: u8 = 9;

/// The `pack-options.level` of a packer whose manifest does not name [`PackerFeature::Level`],
/// whatever was asked; it is also what a pack uses while nobody chose a level.
pub const DEFAULT_LEVEL: u8 = 6;

/// The `attributes` bits the host keeps: read-only, hidden, system and archive.
pub const ATTRIBUTE_MASK: u32 = 0x1 | 0x2 | 0x4 | 0x20;

/// What an entry is (`types.entry-kind`).
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EntryKind {
    File,
    Folder,
    /// Shown, never followed.
    Link,
}

/// One entry as a listing answers it (`types.entry`).
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    /// The last name, without a folder.
    pub name: String,
    pub kind: EntryKind,
    /// Unpacked bytes; `None` where the format does not say, and such a file is not read.
    pub size: Option<u64>,
    /// RFC 3339 in UTC, when the format knows it.
    pub modified: Option<String>,
    /// The Windows `FILE_ATTRIBUTE_*` bits of [`ATTRIBUTE_MASK`].
    pub attributes: u32,
}

/// What `open` answers about the archive.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct ArchiveInfo {
    /// The count the header announces, if it does.
    pub entries: Option<u64>,
    /// A solid archive: its entries unpack only in the plugin's order.
    pub sequential: bool,
    /// Names or entries need a password.
    pub encrypted: bool,
}

/// One entry of the archive. Its index is its position in the listing, from 0, across batches.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ArchiveEntry {
    /// The `/`-separated folder inside the archive, empty at the top.
    pub folder: String,
    pub entry: Entry,
    /// Bytes the entry takes inside the archive, where the format says per entry.
    pub packed: Option<u64>,
    pub encrypted: bool,
}

/// One file or folder to pack; its contents are `pack-sources.open` of its position.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PackEntry {
    /// `/`-separated inside the archive, cleaned by the host.
    pub path: String,
    /// [`EntryKind::File`] or [`EntryKind::Folder`].
    pub kind: EntryKind,
    pub size: u64,
    pub modified: Option<String>,
    pub attributes: u32,
}

/// How to pack.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct PackOptions {
    /// 0 (store) to [`MAX_LEVEL`]; [`DEFAULT_LEVEL`] without the feature `level`.
    pub level: u8,
    /// Only for a manifest with the feature `encrypt`.
    pub password: Option<String>,
}

/// What a manifest's `[packer] features` may name beside listing, extracting and testing, which
/// every packer does.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PackerFeature {
    /// `pack` without a base: a new archive.
    Pack,
    /// `pack` with a base: adding to an archive.
    Modify,
    /// `delete`.
    Delete,
    /// `pack-options.password`; in the contract, refused in a manifest until the pack dialog has
    /// its field.
    Encrypt,
    /// `pack-options.level` changes what `pack` writes: the pack dialog shows the level, and
    /// `archives_pack` takes one. Only beside [`PackerFeature::Pack`] (RC-130-05).
    Level,
}

impl PackerFeature {
    /// The name the manifest uses.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pack => "pack",
            Self::Modify => "modify",
            Self::Delete => "delete",
            Self::Encrypt => "encrypt",
            Self::Level => "level",
        }
    }
}

/// What a packer plugin may ask of its host: the `host`, `source`, `sink`, `settings`,
/// `entry-sinks` and `pack-sources` interfaces of its world.
pub trait PackerHost {
    /// Writes a line to rCommander's log; the host caps and masks it.
    fn log(&mut self, level: &str, message: &str);
    /// The value of the manifest's setting `name`; `None` for a name it does not declare.
    fn setting(&mut self, name: &str) -> Option<String>;
    /// The source's name, size and time, never its folder.
    fn info(&mut self, src: Source) -> SourceInfo;
    /// At most 1 MiB of the source from `offset`.
    fn read_at(&mut self, src: Source, offset: u64, length: u32) -> Result<Vec<u8>, Failure>;
    /// At most 1 MiB into the sink at `offset`.
    fn write_at(&mut self, out: Sink, offset: u64, bytes: &[u8]) -> Result<(), Failure>;
    /// Whether the person stopped the job.
    fn should_stop(&mut self) -> bool;
    /// The sink for entry `index` of the running `extract`; each asked-for index at most once.
    fn open_entry(&mut self, index: u64) -> Result<Sink, Failure>;
    /// The entry is complete; the host checks its length against the listing.
    fn finish_entry(&mut self, out: Sink) -> Result<(), Failure>;
    /// The contents of `entries[index]` of the running `pack`.
    fn open_pack_source(&mut self, index: u32) -> Result<Source, Failure>;
    /// Done with a pack source.
    fn close_pack_source(&mut self, src: Source);
}

/// The logic of a packer plugin: `interface packer`. A store lives for one opened archive
/// (`open`, `list`, `extract`) or for one `pack` or `delete`.
pub trait Packer {
    /// Reads the archive's header. `bad-data` declines a file that is no archive of the format;
    /// `wrong-password` asks for a password, or says the one given does not fit.
    fn open(
        &mut self,
        host: &mut dyn PackerHost,
        archive: Source,
        password: Option<&str>,
    ) -> Result<ArchiveInfo, Failure>;

    /// The next batch of the listing, at most [`MAX_LIST_BATCH`] entries; empty at the end.
    fn list(&mut self, host: &mut dyn PackerHost) -> Result<Vec<ArchiveEntry>, Failure>;

    /// Extracts the entries at `indices`, each into [`PackerHost::open_entry`]'s sink and
    /// finished with [`PackerHost::finish_entry`]; answers the entries that failed.
    fn extract(
        &mut self,
        host: &mut dyn PackerHost,
        indices: &[u64],
    ) -> Result<Vec<(u64, Failure)>, Failure>;

    /// Writes a new archive into `target`: the entries of `base` (adding), then `entries`.
    fn pack(
        &mut self,
        host: &mut dyn PackerHost,
        target: Sink,
        base: Option<Source>,
        entries: &[PackEntry],
        options: &PackOptions,
    ) -> Result<(), Failure>;

    /// Writes `base` without the entries at `indices` into `target`.
    fn delete(
        &mut self,
        host: &mut dyn PackerHost,
        base: Source,
        target: Sink,
        indices: &[u64],
    ) -> Result<(), Failure>;
}

#[cfg(test)]
#[path = "packer_tests.rs"]
mod tests;
