//! What a tree of files answers, held to the host's rules (RC-120-41; `docs/plugins.md`,
//! "Validation of plugin output").
//!
//! Checked here: how many entries a batch has, how long a name and a cursor are, that a cursor
//! moves on, sizes, times and attribute bits. **Not checked here**: what a name means. A `/` or `\`
//! in it, `.`, `..`, an empty name, control and direction characters and a name listed twice reach
//! the caller as they are; the engine's `Vfs` backend drops them.

use rc_plugin_api::{
    filesystem::{Entry, EntryKind, Listing, MAX_CURSOR_BYTES, MAX_LIST_BATCH, valid_version},
    packer::ATTRIBUTE_MASK,
};
use rc_plugin_types::{Failure, FailureKind};

use crate::{
    bindings::{
        filesystem_world::exports::rcommander::plugin::filesystem as wit, rcommander::plugin::types,
    },
    content::datetime,
    failure::{self, codes},
    packer::MAX_NAME_BYTES,
};

/// The largest size taken: 2^63 - 1.
pub(super) const MAX_SIZE: u64 = u64::MAX >> 1;

/// One batch, asked for with `cursor`.
pub(super) fn listing(raw: wit::Listing, cursor: Option<&str>) -> Result<Listing, Failure> {
    if raw.entries.len() > MAX_LIST_BATCH {
        return Err(failure::coded(
            FailureKind::BadData,
            codes::PLUGIN_LISTING_TOO_LARGE,
        ));
    }
    if let Some(next) = raw.next.as_deref() {
        if next.len() > MAX_CURSOR_BYTES {
            return Err(failure::bad_output("cursor_length"));
        }
        // The same batch again, for ever.
        if cursor == Some(next) {
            return Err(failure::bad_output("cursor_unchanged"));
        }
    }
    Ok(Listing {
        entries: raw
            .entries
            .into_iter()
            .map(entry)
            .collect::<Result<_, _>>()?,
        next: raw.next,
    })
}

/// One entry: a size or a time no file has is unknown, a name longer than any refuses the answer.
pub(super) fn entry(raw: types::Entry) -> Result<Entry, Failure> {
    if raw.name.len() > MAX_NAME_BYTES {
        return Err(failure::bad_output("entry_name"));
    }
    let kind = match raw.kind {
        types::EntryKind::File => EntryKind::File,
        types::EntryKind::Folder => EntryKind::Folder,
        types::EntryKind::Link => EntryKind::Link,
    };
    Ok(Entry {
        name: raw.name,
        kind,
        // Only a file has a size to read against.
        size: size(raw.size).filter(|_| kind == EntryKind::File),
        modified: raw.modified.as_deref().and_then(datetime),
        attributes: raw.attributes & ATTRIBUTE_MASK,
    })
}

/// The version of a file (RC-130-13). One the contract does not allow is refused, not taken for
/// "not known": the plugin claims to know, and comparing size and time in its place would hide that
/// it does not. A cut or cleaned one could be equal to another file's.
pub(super) fn version(raw: Option<String>) -> Result<Option<String>, Failure> {
    match raw {
        Some(version) if !valid_version(&version) => Err(failure::bad_output("version")),
        version => Ok(version),
    }
}

/// A size, unknown when it is 2^63 or more.
pub(super) fn size(raw: Option<u64>) -> Option<u64> {
    raw.filter(|size| *size <= MAX_SIZE)
}

#[cfg(test)]
#[path = "validate_tests.rs"]
mod tests;
