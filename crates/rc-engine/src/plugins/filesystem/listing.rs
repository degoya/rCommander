//! A folder of a plugin's tree: every batch, held to what a server's listing is held to.
//!
//! The plugin's answer is hostile input. A name that is not one entry of the folder - the check of
//! SFTP and FTP, `rc_vfs::safe_listed_name` - or that turns the reading direction is dropped and
//! counted, and so is a name listed before. A folder of more than [`MAX_ENTRIES`] is refused whole,
//! where a batch counts as an entry at least, so batches of nothing end too; the host refused a
//! larger batch and a cursor that stays the same already.

use std::{collections::HashSet, path::Path, time::Duration, time::SystemTime};

use rc_plugin_api::filesystem::{self, EntryKind as PluginKind};
use rc_plugin_types::{Failure, FailureKind};
use rc_vfs::{Attributes, Entry, EntryKind, VfsError, WindowsFlags, safe_listed_name};
use tokio::sync::mpsc::{self, Sender};

use super::{
    super::PLUGIN_LISTING_TOO_LARGE,
    attributes::{ARCHIVE, HIDDEN, READ_ONLY, SYSTEM},
    call::Refusal,
    errors::{bad_output, told_error, wire_path},
    pool::Urgency,
    vfs::TreeVfs,
};

/// How many names one folder may list.
pub(super) const MAX_ENTRIES: usize = 1_000_000;
/// How long one listing may take, over all its batches: a server's limit.
const LISTING_TIMEOUT: Duration = rc_vfs::DEFAULT_LISTING_TIMEOUT;

/// The seconds since 1970 of the first and the last time taken: 1601 to 9999.
const TIMES: std::ops::RangeInclusive<i64> = -11_644_473_600..=253_402_300_799;

/// `listed` as an entry named `name`. A link leads nowhere: the contract describes links and does
/// not follow them.
pub(super) fn entry_of(listed: &filesystem::Entry, name: String) -> Entry {
    let kind = match listed.kind {
        PluginKind::File => EntryKind::File,
        PluginKind::Folder => EntryKind::Dir,
        PluginKind::Link => EntryKind::Symlink {
            target: std::path::PathBuf::new(),
            target_kind: None,
        },
    };
    let set = |bit| listed.attributes & bit != 0;
    Entry {
        size: match listed.kind {
            PluginKind::File => listed.size.filter(|size| i64::try_from(*size).is_ok()),
            PluginKind::Folder | PluginKind::Link => None,
        }
        .unwrap_or(0),
        modified: listed.modified.as_deref().and_then(time_of),
        attributes: Attributes {
            readonly: set(READ_ONLY),
            windows: Some(WindowsFlags {
                hidden: set(HIDDEN),
                system: set(SYSTEM),
                archive: set(ARCHIVE),
            }),
            ..Attributes::default()
        },
        hidden: set(HIDDEN) || name.starts_with('.'),
        ..Entry::new(name, kind)
    }
}

fn time_of(text: &str) -> Option<SystemTime> {
    let stamp: jiff::Timestamp = text.parse().ok()?;
    if !TIMES.contains(&stamp.as_second()) {
        return None;
    }
    let since = stamp.as_duration();
    if since.is_negative() {
        SystemTime::UNIX_EPOCH.checked_sub(since.unsigned_abs())
    } else {
        SystemTime::UNIX_EPOCH.checked_add(since.unsigned_abs())
    }
}

/// What of a folder's names was taken so far.
pub(super) struct Names {
    seen: HashSet<String>,
    case_sensitive: bool,
    counted: usize,
    limit: usize,
    dropped: u64,
}

impl Names {
    pub(super) fn new(case_sensitive: bool, limit: usize) -> Self {
        Self {
            seen: HashSet::new(),
            case_sensitive,
            counted: 0,
            limit,
            dropped: 0,
        }
    }

    /// The entries of the next batch that are entries of the folder.
    pub(super) fn take(&mut self, batch: &[filesystem::Entry]) -> Result<Vec<Entry>, Failure> {
        self.counted = self.counted.saturating_add(batch.len().max(1));
        if self.counted > self.limit {
            return Err(Failure::coded(
                FailureKind::BadData,
                PLUGIN_LISTING_TOO_LARGE,
            ));
        }
        let mut entries = Vec::with_capacity(batch.len());
        for listed in batch {
            let name = &listed.name;
            let named = safe_listed_name(name) && !name.chars().any(rc_rename::turns_direction);
            let first = named
                && self.seen.insert(if self.case_sensitive {
                    name.clone()
                } else {
                    name.to_lowercase()
                });
            if first {
                entries.push(entry_of(listed, name.clone()));
            } else {
                self.dropped += 1;
            }
        }
        Ok(entries)
    }
}

impl TreeVfs {
    /// The folder `dir`, its batches handed to `batches` as they come; early, without an error,
    /// once the receiver is gone. How many names were dropped.
    pub(super) async fn list_into(
        &self,
        dir: &Path,
        batches: &Sender<Vec<Entry>>,
    ) -> Result<u64, VfsError> {
        match tokio::time::timeout(LISTING_TIMEOUT, self.batches_into(dir, batches)).await {
            Ok(listed) => listed,
            Err(_) => Err(VfsError::TimedOut {
                path: dir.to_path_buf(),
                seconds: LISTING_TIMEOUT.as_secs(),
            }),
        }
    }

    /// Whether a listing of `dir` shows anything; it ends with its first entries.
    pub(super) async fn shows_entries(&self, dir: &Path) -> bool {
        let (batches, mut shown) = mpsc::channel(1);
        tokio::select! {
            biased;
            first = shown.recv() => return first.is_some(),
            // Failed or at its end; its only batch may have come with that.
            _ = self.list_into(dir, &batches) => {}
        }
        shown.try_recv().is_ok()
    }

    async fn batches_into(
        &self,
        dir: &Path,
        batches: &Sender<Vec<Entry>>,
    ) -> Result<u64, VfsError> {
        let wire = wire_path(dir)?;
        let refused = |refusal: &Refusal| told_error(refusal, dir);
        let mut names = Names::new(self.tree.case_sensitive, MAX_ENTRIES);
        let mut cursor: Option<String> = None;
        loop {
            let (path, at) = (wire.clone(), cursor.clone());
            let listing = self
                .call(Urgency::Short, move |store, asker| {
                    Box::pin(async move { store.list(asker, &path, at.as_deref()).await })
                })
                .await
                .map_err(|refusal| refused(&refusal))?;
            let entries = names
                .take(&listing.entries)
                .map_err(|failure| refused(&failure.into()))?;
            if !entries.is_empty() && batches.send(entries).await.is_err() {
                break;
            }
            match listing.next {
                None => break,
                Some(next) if cursor.as_ref() == Some(&next) => {
                    return Err(refused(&bad_output().into()));
                }
                next => cursor = next,
            }
        }
        if names.dropped > 0 {
            // The count alone: the names are what is wrong with them.
            tracing::warn!(
                plugin = %self.tree.plugin,
                dropped = names.dropped,
                "a plugin's folder listed names that are no entries of it"
            );
        }
        Ok(names.dropped)
    }
}

#[cfg(test)]
#[path = "listing_tests.rs"]
mod tests;
