//! What keeps a malicious archive harmless: entry names cleaned into paths that stay inside the
//! archive, and the limits that stop an archive bomb.
//!
//! A name is never joined to a real path. One that climbs out (`..`), is absolute, starts with a
//! drive letter or a UNC prefix is listed under its cleaned path and marked with the
//! [`UnsafeName`] it showed; backslashes are separators, as Windows reads them. On Windows every
//! part is also made a name Windows can hold, as 7-Zip unpacks it there ([`windows_name`],
//! RC-110-92): a `C:` or `x.exe:Zone.Identifier` in the middle of a name would otherwise be a
//! drive or a data stream once joined to the target.

mod windows_name;

use std::path::Path;

use serde::{Deserialize, Serialize};

use super::tree::{RawEntry, RawKind};
use crate::{Result, VfsError, drive_letter};

/// Why a stored entry name was not safe to use as a path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UnsafeName {
    /// A `..` component: the name climbs out of the archive (zip slip).
    ParentDir,
    /// A leading `/` or `\`.
    Absolute,
    /// A drive letter (`C:`).
    DriveLetter,
    /// A UNC prefix (`\\server\share`, `//server/share`).
    Unc,
}

/// [`ArchiveLimits::max_decoder_memory`] unless configured: 256 MiB, more than every preset of
/// xz and 7-Zip asks for (64 MiB at most).
const DEFAULT_DECODER_MEMORY: u64 = 256 << 20;

/// [`ArchiveLimits::max_unpacked_size`] unless configured: 64 GiB (RC-110-62; 1 TiB before), so
/// an archive of about 130 MiB at the ratio's 500:1 cannot ask for more; an unpacking holds its
/// files against the target's free space besides.
const DEFAULT_UNPACKED_SIZE: u64 = 64 << 30;

/// [`ArchiveLimits::max_depth`] unless configured: a path of 4096 bytes, the longest Linux takes in
/// one piece, has at most 2048 parts; real archives stay below a hundred.
const DEFAULT_DEPTH: u64 = 2048;

/// [`ArchiveLimits::max_name_len`] unless configured: 64 KiB, what the length field of a zip can
/// state at most and more than Linux (4096 bytes) and Windows (32,767 characters) open.
const DEFAULT_NAME_LEN: u64 = 64 << 10;

/// [`ArchiveLimits::max_name_bytes`] unless configured: 256 MiB, for an archive of a million
/// entries still more than 260 bytes each.
const DEFAULT_NAME_BYTES: u64 = 256 << 20;

/// [`ArchiveLimits::max_header_bytes`] unless configured: 16 MiB. Extended attributes and access
/// lists in PAX records take kilobytes, the block map of a badly fragmented sparse file a few MiB.
const DEFAULT_HEADER_BYTES: u64 = 16 << 20;

/// The limits against archive bombs, with safe defaults; the settings may raise them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ArchiveLimits {
    /// Entries an archive may have, the directories made up for paths without an entry of their
    /// own included; more refuse the listing.
    pub max_entries: u64,
    /// Bytes all entries may unpack to together; more refuse the listing, and a compressed
    /// stream stops unpacking there.
    pub max_unpacked_size: u64,
    /// Unpacked bytes per packed byte an entry (or a compressed stream) may reach once it is
    /// larger than `ratio_threshold`.
    pub max_ratio: u64,
    /// Below this many unpacked bytes the ratio is not checked: a small run of zeros is harmless.
    pub ratio_threshold: u64,
    /// Bytes a decoder may set aside for its dictionary (xz, 7z's LZMA, LZMA2 and PPMd): a header
    /// that asks for more is refused before anything is reserved (RC-080-35).
    pub max_decoder_memory: u64,
    /// Parts the path of an entry may have; more refuse the listing.
    pub max_depth: u64,
    /// Bytes the stored name or link target of an entry may have; more refuse the listing.
    pub max_name_len: u64,
    /// Bytes the names and link targets of all entries may have together, as a listing holds
    /// them all; more refuse it.
    pub max_name_bytes: u64,
    /// Bytes a tar may take for the headers of one entry (long names, PAX records, the map of a
    /// sparse file), which are read into memory whole; more refuse the archive.
    pub max_header_bytes: u64,
}

impl Default for ArchiveLimits {
    fn default() -> Self {
        Self {
            max_entries: 1_000_000,
            max_unpacked_size: DEFAULT_UNPACKED_SIZE,
            max_ratio: 500,
            ratio_threshold: 256 << 20,
            max_decoder_memory: DEFAULT_DECODER_MEMORY,
            max_depth: DEFAULT_DEPTH,
            max_name_len: DEFAULT_NAME_LEN,
            max_name_bytes: DEFAULT_NAME_BYTES,
            max_header_bytes: DEFAULT_HEADER_BYTES,
        }
    }
}

impl ArchiveLimits {
    /// Whether `unpacked` bytes out of `packed` pass the ratio.
    fn over_ratio(&self, unpacked: u64, packed: u64) -> bool {
        unpacked >= self.ratio_threshold && unpacked > packed.saturating_mul(self.max_ratio)
    }

    /// The decoder memory limit in KiB, as lzma-rust2 takes it; never `u32::MAX`, which turns
    /// its limit off.
    pub(crate) fn decoder_memory_kib(&self) -> u32 {
        u32::try_from(self.max_decoder_memory / 1024)
            .unwrap_or(u32::MAX)
            .min(u32::MAX - 1)
    }

    /// Checked before a decoder is made: the `needed` bytes its header asks for.
    pub(crate) fn check_decoder_memory(&self, needed: u64, path: &Path) -> Result<()> {
        if needed > self.max_decoder_memory {
            return Err(VfsError::ArchiveDecoderMemory {
                path: path.to_path_buf(),
            });
        }
        Ok(())
    }

    /// Checked before an entry is read: its stated size against its packed size, where the
    /// format knows it per entry (zip, 7z).
    pub(crate) fn check_entry(&self, size: u64, packed: Option<u64>, path: &Path) -> Result<()> {
        match packed {
            Some(packed) if self.over_ratio(size, packed) => Err(limit(path, "compression ratio")),
            _ => Ok(()),
        }
    }

    /// Checked while a compressed stream unpacks (tar.gz, a single .xz): the bytes out so far
    /// against the bytes in so far.
    pub(crate) fn check_stream(&self, unpacked: u64, packed: u64, path: &Path) -> Result<()> {
        if unpacked > self.max_unpacked_size {
            return Err(limit(path, "unpacked size"));
        }
        if self.over_ratio(unpacked, packed) {
            return Err(limit(path, "compression ratio"));
        }
        Ok(())
    }
}

pub(super) fn limit(path: &Path, limit: &'static str) -> VfsError {
    VfsError::ArchiveLimit {
        path: path.to_path_buf(),
        limit,
    }
}

/// The entry count and the stated sizes of a listing, counted while it is read so a bomb stops
/// the scan instead of filling memory.
pub(crate) struct Budget<'a> {
    limits: &'a ArchiveLimits,
    path: &'a Path,
    entries: u64,
    unpacked: u64,
    /// The archive file's own size, when known.
    archive_len: Option<u64>,
    /// The stated sizes of the entries below the ratio threshold, which [`ArchiveLimits::
    /// check_entry`] never asks about: held together against the archive's size.
    small_unpacked: u64,
    /// The packed sizes the format states, summed: more than the archive holds means entries
    /// share their data.
    packed: u64,
    /// The bytes of the names and link targets so far.
    name_bytes: u64,
}

impl<'a> Budget<'a> {
    pub(crate) fn new(limits: &'a ArchiveLimits, path: &'a Path) -> Self {
        Self {
            limits,
            path,
            entries: 0,
            unpacked: 0,
            archive_len: None,
            small_unpacked: 0,
            packed: 0,
            name_bytes: 0,
        }
    }

    /// The same budget, also held against the archive file's `len`: entries that each pass the
    /// ratio may still add up to a bomb - a zip whose entries all point at one compressed
    /// kernel (overlapping entries), or many entries each just under the ratio threshold.
    pub(crate) fn of_archive(mut self, len: Option<u64>) -> Self {
        self.archive_len = len;
        self
    }

    /// Counts one more entry of `size` stated bytes, `packed` of them stored where the format
    /// says.
    pub(crate) fn admit(&mut self, size: u64, packed: Option<u64>) -> Result<()> {
        self.entries += 1;
        if self.entries > self.limits.max_entries {
            return Err(limit(self.path, "entry count"));
        }
        self.unpacked = self.unpacked.saturating_add(size);
        if self.unpacked > self.limits.max_unpacked_size {
            return Err(limit(self.path, "unpacked size"));
        }
        let Some(len) = self.archive_len else {
            return Ok(());
        };
        self.packed = self.packed.saturating_add(packed.unwrap_or(0));
        if self.packed > len {
            return Err(limit(self.path, "overlapping entries"));
        }
        if size < self.limits.ratio_threshold {
            self.small_unpacked = self.small_unpacked.saturating_add(size);
            if self.limits.over_ratio(self.small_unpacked, len) {
                return Err(limit(self.path, "total compression ratio"));
            }
        }
        Ok(())
    }

    /// Counts the name and the link target of `entry`, before the listing keeps them.
    pub(crate) fn admit_name(&mut self, entry: &RawEntry) -> Result<()> {
        let target = match &entry.kind {
            RawKind::Symlink(target) => target.len() as u64,
            _ => 0,
        };
        let name = entry.name.len() as u64;
        if name.max(target) > self.limits.max_name_len {
            return Err(limit(self.path, "name length"));
        }
        self.name_bytes = self.name_bytes.saturating_add(name).saturating_add(target);
        if self.name_bytes > self.limits.max_name_bytes {
            return Err(limit(self.path, "length of all names"));
        }
        Ok(())
    }
}

/// A stored name as path components inside the archive, and what was wrong with it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CleanName {
    /// The components, without empty ones, `.`, `..`, a root, a drive or a UNC prefix.
    pub parts: Vec<String>,
    /// The first unsafe trait the name showed; `None` for an ordinary name.
    pub issue: Option<UnsafeName>,
}

/// Cleans a stored name as the archive view lists it on this system: [`clean_name_for`] with
/// Windows' rules on Windows.
pub(crate) fn clean_name_here(name: &str) -> CleanName {
    clean_name_for(name, cfg!(windows))
}

/// Cleans a stored name for a system that keeps Windows' rules (`windows`) or not: the parts
/// [`clean_name`] leaves, each made a name Windows can hold when `windows` - `<>:"|?*` and
/// control characters become `_`, a device name gets a `_` in front, a dot or space at the end
/// becomes `_`. Such a part is renamed, not unsafe: unpacking writes it under the new name, as
/// 7-Zip does; the stored name stays in [`ArchiveEntryInfo::stored_name`].
///
/// [`ArchiveEntryInfo::stored_name`]: super::ArchiveEntryInfo::stored_name
pub(crate) fn clean_name_for(name: &str, windows: bool) -> CleanName {
    let mut clean = clean_name(name);
    if windows {
        for part in &mut clean.parts {
            if let Some(held) = windows_name::holdable(part) {
                *part = held;
            }
        }
    }
    clean
}

/// Cleans a stored name: `/` and `\` separate, `..` and every prefix are dropped and noted. The
/// parts may still be names Windows cannot hold ([`clean_name_for`]).
pub(crate) fn clean_name(name: &str) -> CleanName {
    let bytes = name.as_bytes();
    let separator = |byte: u8| byte == b'/' || byte == b'\\';
    let mut issue = None;
    let mut rest = name;
    if bytes.len() >= 2 && separator(bytes[0]) && separator(bytes[1]) {
        issue = Some(UnsafeName::Unc);
    } else if drive_letter(name).is_some() {
        issue = Some(UnsafeName::DriveLetter);
        // Both bytes are ASCII, so 2 is a character boundary.
        rest = &name[2..];
    } else if bytes.first().is_some_and(|&byte| separator(byte)) {
        issue = Some(UnsafeName::Absolute);
    }
    let mut parts = Vec::new();
    for part in rest.split(['/', '\\']) {
        match part {
            "" | "." => {}
            ".." => {
                if issue.is_none() {
                    issue = Some(UnsafeName::ParentDir);
                }
            }
            part => parts.push(part.to_owned()),
        }
    }
    CleanName { parts, issue }
}

#[cfg(test)]
#[path = "safety_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "safety/limits_tests.rs"]
mod limits_tests;
