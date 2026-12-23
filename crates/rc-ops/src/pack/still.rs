//! "Move to archive" removes what went into the archive (RC-130-22): right before a source is
//! removed it is looked at again and held against the entry it was packed by. One of another
//! size, time or kind stays and is a failure of its own - never a question, as asking again would
//! change nothing.
//!
//! - Times are compared as exactly as both are known: to the second where one has no fraction,
//!   and not at all where one is missing. A file of the same size and time counts as the same.
//! - A link is held to where it leads, not to what is there: removing it removes the link alone,
//!   and its target may have been moved into the archive just before it.
//! - An FTP server without `MLSD` lists minutes or days, in a time zone of its own, and links by
//!   their own size, where a look at one file gives seconds in UTC and the link's target. An entry
//!   that differs there is held against a new listing of its folder, read once for the packed
//!   files of the folder that follow each other. A file of another size needs none: it stays.
//! - A source whose version is known goes by that instead (`versions.rs`).

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    time::SystemTime,
};

use rc_vfs::{Entry, EntryKind, VfsError, unix_seconds};

use crate::{
    runner::{Runner, Step},
    staging::is_remote,
    walk::Item,
};

/// The folder listed last, by name.
#[derive(Default)]
pub(super) struct Listing {
    dir: PathBuf,
    entries: HashMap<String, Entry>,
}

impl Runner {
    /// Removes the source of the packed `item` if it is still what was packed; whether it was.
    pub(super) async fn remove_packed(
        &self,
        item: &Item,
        listing: &mut Option<Listing>,
    ) -> Result<bool, Step> {
        if !self.version_known(&item.path) && !self.still_packed(item, listing).await? {
            return Ok(false);
        }
        self.remove_read(&item.path).await?;
        Ok(true)
    }

    /// Whether the source of `item` is what it was when it was counted. One that is gone is left
    /// to the removal to report.
    async fn still_packed(&self, item: &Item, listing: &mut Option<Listing>) -> Result<bool, Step> {
        let now = match self.src.stat(&item.path).await {
            Ok(now) if same(&item.entry, &now) => return Ok(true),
            // A listing read before would not know of it.
            Ok(now) if resized(&item.entry, &now) => return Ok(false),
            Ok(now) => Some(now),
            Err(VfsError::NotFound { .. }) => None,
            Err(error) => return Err(error.into()),
        };
        // A source named by the job was looked at itself; only what lies below one was listed.
        let below = item.rel.components().count() > 1;
        if below
            && is_remote(&self.src_id)
            && coarse(&item.entry)
            && let (Some(dir), Some(name)) = (item.path.parent(), item.path.file_name())
        {
            let listed = self.listed(dir, listing).await?;
            if let Some(entry) = listed.entries.get(name.to_string_lossy().as_ref()) {
                return Ok(same(&item.entry, entry));
            }
        }
        Ok(now.is_none())
    }

    /// The listing of `dir`: the one in `listing`, or a new one put there.
    async fn listed<'a>(
        &self,
        dir: &Path,
        listing: &'a mut Option<Listing>,
    ) -> Result<&'a Listing, Step> {
        if listing.as_ref().is_none_or(|listing| listing.dir != dir) {
            let entries = self.src.list(dir).await?;
            *listing = Some(Listing {
                dir: dir.to_path_buf(),
                entries: entries
                    .into_iter()
                    .map(|entry| (entry.name.clone(), entry))
                    .collect(),
            });
        }
        Ok(listing.get_or_insert_default())
    }
}

/// Whether `now` is what `packed` was.
fn same(packed: &Entry, now: &Entry) -> bool {
    match (&packed.kind, &now.kind) {
        (EntryKind::Symlink { target: old, .. }, EntryKind::Symlink { target: new, .. }) => {
            old == new
        }
        (old, new) => {
            old == new && packed.size == now.size && same_time(packed.modified, now.modified)
        }
    }
}

/// Whether both are files, of two sizes: a listing states a file's size as a look at it does.
fn resized(packed: &Entry, now: &Entry) -> bool {
    packed.kind == EntryKind::File && now.kind == EntryKind::File && packed.size != now.size
}

/// Whether two times are one, as far as both are known.
fn same_time(a: Option<SystemTime>, b: Option<SystemTime>) -> bool {
    let (Some(a), Some(b)) = (a, b) else {
        return true;
    };
    a == b || ((whole_second(a) || whole_second(b)) && unix_seconds(a) == unix_seconds(b))
}

fn whole_second(time: SystemTime) -> bool {
    time.duration_since(SystemTime::UNIX_EPOCH)
        .is_ok_and(|since| since.subsec_nanos() == 0)
}

/// Whether a listing may have told less of `entry` than a look at it alone does: a link, or a
/// time on the full minute.
fn coarse(entry: &Entry) -> bool {
    matches!(entry.kind, EntryKind::Symlink { .. })
        || entry.modified.is_some_and(|time| {
            whole_second(time) && unix_seconds(time).is_some_and(|secs| secs % 60 == 0)
        })
}

#[cfg(test)]
#[path = "still_tests.rs"]
mod tests;
