//! What a person saw before the job was made (RC-130-26). The copies and deletes of a
//! synchronization ([`crate::JobOptions::as_seen`]) stand for a comparison that may be minutes
//! old by the time they run: they carry its files along ([`SeenFiles`]) and act on nothing else.
//!
//! - **A delete** looks at each source right before it goes: every entry below it has to be known
//!   with the size and time it had, and its counterpart on the other side as it was - missing, if
//!   it was missing. Else the source stays and the step fails with `changed_since_compared`.
//!   Entries that are gone by then hinder nothing.
//! - **A copy** that would replace a file by an answer given in advance or "for all" does so only
//!   while both files are the ones seen. Else the person is asked about this one; where nobody can
//!   be asked, the file fails with `changed_since_compared`. A new file, also one that appeared
//!   in a copied folder since, takes nobody's place and is copied.
//!
//! A job whose files are not known any more, after a restart, has seen none of them.

use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant, SystemTime},
};

use rc_vfs::{BackendId, Entry, EntryKind, Vfs, VfsError, VfsPath};

use crate::{
    ErrorPolicy, OpsError,
    runner::{Runner, Step, Stop, attempt},
};

/// The files and folders of a comparison, and where each entry to delete has its counterpart.
#[derive(Default)]
pub struct SeenFiles {
    entries: HashMap<VfsPath, SeenEntry>,
    beside: HashMap<VfsPath, (Arc<dyn Vfs>, VfsPath)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct SeenEntry {
    is_dir: bool,
    size: u64,
    modified: Option<SystemTime>,
}

/// How an entry compares with what was seen of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Look {
    Same,
    /// All but the time.
    OtherTime,
    Another,
}

impl SeenEntry {
    fn look(&self, now: &Entry) -> Look {
        if self.is_dir {
            // A folder's own time says nothing about what lies in it.
            return if now.kind == EntryKind::Dir {
                Look::Same
            } else {
                Look::Another
            };
        }
        if now.is_dir_like() || now.size != self.size {
            Look::Another
        } else if now.modified == self.modified {
            Look::Same
        } else {
            Look::OtherTime
        }
    }
}

impl SeenFiles {
    /// The file or folder at `path`, as its folder listed it.
    pub fn note(&mut self, path: VfsPath, is_dir: bool, size: u64, modified: Option<SystemTime>) {
        let seen = SeenEntry {
            is_dir,
            size,
            modified,
        };
        self.entries.insert(path, seen);
    }

    /// `path` goes because of what is, or is not, at `counterpart` on `vfs`.
    pub fn beside(&mut self, path: VfsPath, vfs: Arc<dyn Vfs>, counterpart: VfsPath) {
        self.beside.insert(path, (vfs, counterpart));
    }
}

/// How long a folder listed again tells what its files are now.
const FRESH: Duration = Duration::from_secs(5);
/// A folder that takes long to list is believed so many times as long, else each of its files
/// would cost a listing.
const TIMES_TAKEN: u32 = 10;
/// How many folders listed again are remembered: the one read from and the one written to.
const SIDES: usize = 2;

/// A folder listed again, by name (`Runner::relisted`).
pub(crate) struct Relisted {
    folder: VfsPath,
    entries: HashMap<String, Entry>,
    at: Instant,
    took: Duration,
}

impl Relisted {
    /// Whether the listing still holds at `now`.
    fn fresh(&self, now: Instant) -> bool {
        let believed = FRESH.max(self.took.saturating_mul(TIMES_TAKEN));
        now.saturating_duration_since(self.at) < believed
    }
}

/// Whether looking at one file may tell its time finer or otherwise than its folder's listing does:
/// `LIST` prints minutes, `MDTM` seconds, and a plugin answers the two on its own.
fn times_differ(backend: &BackendId) -> bool {
    matches!(backend, BackendId::Ftp { .. } | BackendId::Plugin { .. })
}

impl Runner {
    /// Whether a copy may ask the person instead of taking the answer given in advance.
    pub(crate) fn may_ask(&self) -> bool {
        self.options.on_error == ErrorPolicy::Ask || self.options.on_conflict.is_none()
    }

    /// Whether the job goes by what was seen, and `source` or the `target` it would replace is
    /// not that any more.
    pub(crate) async fn pair_changed(
        &mut self,
        source: (&VfsPath, &Entry),
        target: (&VfsPath, &Entry),
    ) -> Result<bool, Step> {
        if !self.options.as_seen {
            return Ok(false);
        }
        let (src, dst) = (Arc::clone(&self.src), Arc::clone(&self.dst));
        Ok(!self.as_seen(&src, source.0, source.1).await?
            || !self.as_seen(&dst, target.0, target.1).await?)
    }

    /// Whether `now`, at `path` on `vfs`, is the entry seen there.
    async fn as_seen(
        &mut self,
        vfs: &Arc<dyn Vfs>,
        path: &VfsPath,
        now: &Entry,
    ) -> Result<bool, Step> {
        let Some(files) = self.seen.clone() else {
            return Ok(false);
        };
        let Some(seen) = files.entries.get(path) else {
            return Ok(false);
        };
        Ok(match seen.look(now) {
            Look::Same => true,
            Look::OtherTime if times_differ(&path.backend) => self
                .relisted(vfs, path)
                .await?
                .is_some_and(|listed| seen.look(&listed) == Look::Same),
            Look::OtherTime | Look::Another => false,
        })
    }

    /// The entry at `path` as its folder lists it now. The last folder of each side is remembered
    /// for a short while ([`Relisted::fresh`]), so a folder's files do not cost a listing each.
    async fn relisted(
        &mut self,
        vfs: &Arc<dyn Vfs>,
        path: &VfsPath,
    ) -> Result<Option<Entry>, Step> {
        let (Some(parent), Some(name)) = (path.path.parent(), path.path.file_name()) else {
            return Ok(None);
        };
        let name = name.to_string_lossy();
        let folder = VfsPath {
            backend: path.backend.clone(),
            path: parent.to_path_buf(),
        };
        let now = Instant::now();
        self.relisted.retain(|known| known.fresh(now));
        if let Some(known) = self.relisted.iter().find(|known| known.folder == folder) {
            return Ok(known.entries.get(&*name).cloned());
        }
        let listed = vfs.list(parent).await?;
        let known = Relisted {
            folder,
            entries: listed
                .into_iter()
                .map(|entry| (entry.name.clone(), entry))
                .collect(),
            at: now,
            took: now.elapsed(),
        };
        let entry = known.entries.get(&*name).cloned();
        if self.relisted.len() == SIDES {
            self.relisted.remove(0);
        }
        self.relisted.push(known);
        Ok(entry)
    }

    /// Whether `top`, about to be deleted, may go: right away for a job that goes by no
    /// comparison, else once it is found as it was seen. `false`: it stays, listed as a failure.
    pub(crate) async fn may_delete(&mut self, top: &VfsPath) -> Result<bool, Stop> {
        if !self.options.as_seen {
            return Ok(true);
        }
        Ok(attempt!(self, top, self.still_as_seen(top).await).is_some())
    }

    /// The sources among `tops` that stay ([`Runner::may_delete`]).
    pub(crate) async fn staying(&mut self, tops: &[VfsPath]) -> Result<HashSet<PathBuf>, Stop> {
        let mut staying = HashSet::new();
        for top in tops {
            self.checkpoint().await?;
            if !self.may_delete(top).await? {
                staying.insert(top.path.clone());
            }
        }
        Ok(staying)
    }

    /// Fails with `changed_since_compared` unless `top`, all below it and its counterpart are as
    /// they were seen.
    async fn still_as_seen(&mut self, top: &VfsPath) -> Result<(), Step> {
        // A retry looks at everything anew.
        self.relisted.clear();
        let changed = |path: &Path| {
            Step::from(OpsError::ChangedSinceSeen {
                path: path.to_path_buf(),
            })
        };
        let beside = self
            .seen
            .as_ref()
            .and_then(|seen| seen.beside.get(top).cloned());
        let Some((other, counterpart)) = beside else {
            return Err(changed(&top.path));
        };
        let was_there = self
            .seen
            .as_ref()
            .is_some_and(|seen| seen.entries.contains_key(&counterpart));
        let unchanged = match other.stat(&counterpart.path).await {
            Ok(now) => was_there && self.as_seen(&other, &counterpart, &now).await?,
            Err(VfsError::NotFound { .. }) => !was_there,
            Err(error) => return Err(error.into()),
        };
        if !unchanged {
            return Err(changed(&counterpart.path));
        }
        let src = Arc::clone(&self.src);
        let mut open = vec![(top.clone(), src.stat(&top.path).await?)];
        while let Some((path, entry)) = open.pop() {
            self.checkpoint().await?;
            if !self.as_seen(&src, &path, &entry).await? {
                return Err(changed(&path.path));
            }
            if entry.kind != EntryKind::Dir {
                continue;
            }
            let listed = src.list_counted(&path.path).await?;
            if listed.left_out > 0 {
                return Err(changed(&path.path));
            }
            open.extend(
                listed
                    .entries
                    .into_iter()
                    .map(|entry| (path.join(&entry.name), entry)),
            );
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "seen_tests.rs"]
mod tests;
