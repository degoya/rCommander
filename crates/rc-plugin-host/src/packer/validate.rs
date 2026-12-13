//! What a packer answers, held to the host's rules before anything is built from it (RC-120-40;
//! `docs/plugins.md`, "Validation of plugin output").
//!
//! Here: the counts (an announced or listed number of entries over the archive limit, a batch
//! over [`MAX_LIST_BATCH`]), the sizes, the attribute bits and the shape of a name (no control
//! character, a bounded length). What a name *means* - `..`, an absolute path, a drive, a UNC
//! prefix, a name Windows cannot hold, two entries on one path - is decided where the built-in
//! formats decide it, `rc_vfs::archive`'s tree and `safety`: the listing reaches the archive
//! view only through them.

use rc_plugin_api::packer::{
    ATTRIBUTE_MASK, ArchiveEntry, ArchiveInfo, Entry, EntryKind, MAX_LIST_BATCH,
};
use rc_plugin_types::{Failure, FailureKind};

use crate::{
    bindings::{
        packer_world::exports::rcommander::plugin::packer as wit, rcommander::plugin::types,
    },
    failure::{self, codes},
};

/// Longest folder of an entry, in bytes.
pub const MAX_FOLDER_BYTES: usize = 4096;
/// Longest name of an entry, in bytes.
pub const MAX_NAME_BYTES: usize = 1024;
/// Longest `modified` kept; an RFC 3339 time is shorter.
const MAX_MODIFIED_CHARS: usize = 40;
/// The largest size taken: 2^63 - 1.
const MAX_SIZE: u64 = u64::MAX >> 1;

fn too_large() -> Failure {
    failure::coded(FailureKind::BadData, codes::PLUGIN_ARCHIVE_TOO_LARGE)
}

/// `open`'s answer; an archive announcing more than `max_entries` is refused before it lists.
pub(crate) fn info(info: wit::ArchiveInfo, max_entries: u64) -> Result<ArchiveInfo, Failure> {
    if info.entries.is_some_and(|entries| entries > max_entries) {
        return Err(too_large());
    }
    Ok(ArchiveInfo {
        entries: info.entries,
        sequential: info.sequential,
        encrypted: info.encrypted,
    })
}

/// One `list` batch after `listed` entries, checked as a whole: a single broken entry refuses
/// the batch, since every later index would stand for another entry.
pub(crate) fn batch(
    batch: Vec<wit::ArchiveEntry>,
    listed: u64,
    max_entries: u64,
) -> Result<Vec<ArchiveEntry>, Failure> {
    if batch.len() > MAX_LIST_BATCH {
        return Err(failure::bad_output("list_batch"));
    }
    if listed.saturating_add(batch.len() as u64) > max_entries {
        return Err(too_large());
    }
    batch.into_iter().map(entry).collect()
}

fn entry(listed: wit::ArchiveEntry) -> Result<ArchiveEntry, Failure> {
    let wit::ArchiveEntry {
        folder,
        entry,
        packed,
        encrypted,
    } = listed;
    if folder.len() > MAX_FOLDER_BYTES
        || entry.name.is_empty()
        || entry.name.len() > MAX_NAME_BYTES
        || folder
            .chars()
            .chain(entry.name.chars())
            .any(char::is_control)
    {
        return Err(failure::bad_output("entry_name"));
    }
    if entry.size.is_some_and(|size| size > MAX_SIZE)
        || packed.is_some_and(|packed| packed > MAX_SIZE)
    {
        return Err(failure::bad_output("entry_size"));
    }
    let kind = match entry.kind {
        types::EntryKind::File => EntryKind::File,
        types::EntryKind::Folder => EntryKind::Folder,
        types::EntryKind::Link => EntryKind::Link,
    };
    Ok(ArchiveEntry {
        folder,
        entry: Entry {
            name: entry.name,
            kind,
            // Only a file has a size to read against.
            size: entry.size.filter(|_| kind == EntryKind::File),
            modified: entry
                .modified
                .filter(|modified| modified.chars().count() <= MAX_MODIFIED_CHARS),
            attributes: entry.attributes & ATTRIBUTE_MASK,
        },
        packed,
        encrypted,
    })
}

#[cfg(test)]
#[path = "validate_tests.rs"]
mod tests;
