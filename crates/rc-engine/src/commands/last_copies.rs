//! Out of a duplicate result no group loses its last copy unasked (RC-130-53). A panel that
//! shows a duplicate result knows each file's group, and its size and time as the search
//! compared it ([`crate::flat::FlatPlan`]; a refresh changes neither). Before a delete is
//! submitted, every group with a file among the sources has to keep one that
//!
//! - is not among the sources nor below a folder of them, nor waits in a delete already queued;
//! - is a file with the size and time the search saw;
//! - is not a deleted file under another name: a hard link, or a path through a linked folder.
//!
//! Else nothing is submitted and [`EngineError::LastCopies`] says so; the person decides, and the
//! command comes again with `delete_last_copies`. What cannot be looked at, or not in time, is no
//! copy. A result by name or size alone is held to the same: its files are only alike, and the
//! check knows no more than the search did.
//!
//! The look is taken when the command comes, not when a waiting job starts. Only the groups
//! touched are looked at; a delete that touches none, and every panel without groups, costs no
//! call.

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, SystemTime},
};

use futures_util::{StreamExt as _, stream};
use rc_ops::JobKind;
use rc_vfs::{BackendId, Entry, EntryKind, Vfs, VfsPath, case_sensitive_at, strip_verbatim};

use crate::recover::LockOrRecover as _;
use crate::{
    Engine, EngineError, PanelId, SeenCopy,
    flat::{FlatPlan, flat_name},
    read_guard,
    search::fold_dots,
};

/// How many groups are looked at at a time.
const AT_A_TIME: usize = 8;
/// How long one look may take. After the first that takes longer nothing more is asked.
const PATIENCE: Duration = Duration::from_secs(10);
/// How long a folder of a server may take to be listed again.
const LISTING: Duration = Duration::from_secs(30);
/// How many files the refusal names.
const NAMED: usize = 3;

impl Engine {
    /// Refuses a delete of `sources` in `panel` that leaves a group of the duplicate result shown
    /// there no unchanged copy. An agent may name a file of the other panel's result, so for one
    /// both are looked at.
    pub(super) async fn keep_last_copies(
        &self,
        panel: PanelId,
        sources: &[VfsPath],
    ) -> Result<(), EngineError> {
        let mut results: Vec<(VfsPath, Arc<FlatPlan>)> = Vec::new();
        {
            let state = self.state();
            let other = read_guard::from_mcp().then(|| panel.other());
            for id in std::iter::once(panel).chain(other) {
                let shown = state.panel(id);
                let Some(flat) = &shown.flat else { continue };
                if flat.plan.groups.is_empty() || results.iter().any(|(_, plan)| *plan == flat.plan)
                {
                    continue;
                }
                results.push((shown.path.clone(), Arc::clone(&flat.plan)));
            }
        }
        let (mut groups, mut names) = (0, Vec::new());
        for (folder, plan) in results {
            let vfs = self.vfs(&folder)?;
            let mut check = Check::new(vfs, folder.backend, plan);
            let touched = check.touched(sources, &self.doomed());
            if touched.is_empty() {
                continue;
            }
            let lost = check.lost(touched).await;
            groups += lost.len();
            names.extend(lost.iter().map(|path| flat_name(&folder.path, path)));
        }
        if groups == 0 {
            return Ok(());
        }
        names.truncate(NAMED);
        Err(EngineError::LastCopies { groups, names })
    }

    /// The sources of the deletes that are queued or running.
    fn doomed(&self) -> Vec<VfsPath> {
        self.inner
            .ops
            .jobs()
            .into_iter()
            .filter(|job| !job.state.is_finished())
            .filter_map(|job| match job.kind {
                JobKind::Delete { sources, .. } => Some(sources),
                _ => None,
            })
            .flatten()
            .collect()
    }
}

/// A group that loses files: the places in the plan of those that go and those that stay.
#[derive(Debug, Default)]
struct Touched {
    going: Vec<usize>,
    staying: Vec<usize>,
}

/// A folder of a server listed again: its path and its entries by name.
type Listed = (PathBuf, HashMap<String, Entry>);

/// One duplicate result held against one delete.
struct Check {
    vfs: Arc<dyn Vfs>,
    backend: BackendId,
    plan: Arc<FlatPlan>,
    case_sensitive: bool,
    /// The keys ([`Check::key`]) of all that goes.
    going: HashSet<PathBuf>,
    /// The same with their folders' links resolved; empty where the backend has no such paths.
    really_going: HashSet<PathBuf>,
    /// The folders whose links were resolved.
    folders: Mutex<HashMap<PathBuf, PathBuf>>,
    listed: tokio::sync::Mutex<Option<Listed>>,
    /// Something did not answer in time.
    silent: AtomicBool,
}

impl Check {
    fn new(vfs: Arc<dyn Vfs>, backend: BackendId, plan: Arc<FlatPlan>) -> Self {
        Self {
            case_sensitive: vfs.capabilities().case_sensitive,
            vfs,
            backend,
            plan,
            going: HashSet::new(),
            really_going: HashSet::new(),
            folders: Mutex::default(),
            listed: tokio::sync::Mutex::default(),
            silent: AtomicBool::new(false),
        }
    }

    /// `path` as one spelling of it: `.` and `..` folded, no `\\?\`, one case where case does not
    /// tell names apart.
    fn key(&self, path: &Path) -> PathBuf {
        let plain = fold_dots(&strip_verbatim(path));
        if case_sensitive_at(self.case_sensitive, &plain) {
            return plain;
        }
        PathBuf::from(plain.to_string_lossy().to_lowercase())
    }

    /// The groups with a file among `sources`. What waits in `doomed` goes too, but touches no
    /// group by itself.
    fn touched(&mut self, sources: &[VfsPath], doomed: &[VfsPath]) -> Vec<Touched> {
        let keys = |paths: &[VfsPath]| -> HashSet<PathBuf> {
            paths
                .iter()
                .filter(|path| path.backend == self.backend)
                .map(|path| self.key(&path.path))
                .collect()
        };
        let (asked, doomed) = (keys(sources), keys(doomed));
        let mut groups: BTreeMap<u32, Touched> = BTreeMap::new();
        for (at, (path, group)) in self.plan.stat.iter().zip(&self.plan.groups).enumerate() {
            let key = self.key(path);
            let group = groups.entry(*group).or_default();
            if covers(&asked, &key) {
                group.going.push(at);
            } else if !covers(&doomed, &key) {
                group.staying.push(at);
            }
        }
        self.going = asked;
        self.going.extend(doomed);
        groups
            .into_values()
            .filter(|group| !group.going.is_empty())
            .collect()
    }

    /// The first file of each of `groups` that keeps no unchanged copy.
    async fn lost(&mut self, groups: Vec<Touched>) -> Vec<PathBuf> {
        if self.backend == BackendId::Local {
            let going: Vec<PathBuf> = self.going.iter().cloned().collect();
            let real: Vec<Option<PathBuf>> =
                stream::iter(going.into_iter().map(|path| self.real(path)))
                    .buffer_unordered(AT_A_TIME)
                    .collect()
                    .await;
            self.really_going = real.into_iter().flatten().collect();
        }
        let check = &*self;
        let lost: Vec<Option<usize>> =
            stream::iter(groups.into_iter().map(|group| check.loses(group)))
                .buffered(AT_A_TIME)
                .collect()
                .await;
        lost.into_iter()
            .flatten()
            .filter_map(|at| self.plan.stat.get(at).cloned())
            .collect()
    }

    /// The place of the first file of `group` that goes, unless a copy stays.
    async fn loses(&self, group: Touched) -> Option<usize> {
        for at in &group.staying {
            if self.stays(*at, &group.going).await {
                return None;
            }
        }
        group.going.first().copied()
    }

    /// Whether the file at place `at` is there as the search saw it, and is none of `going`.
    async fn stays(&self, at: usize, going: &[usize]) -> bool {
        let (Some(path), Some(seen)) = (
            self.plan.stat.get(at),
            self.plan.seen.get(at).and_then(|seen| seen.get()),
        ) else {
            return false;
        };
        let Some(now) = self.ask(PATIENCE, self.vfs.stat(path)).await else {
            return false;
        };
        if now.kind != EntryKind::File || now.size != seen.size {
            return false;
        }
        if !same_time(seen, &now) && !self.listed_as_seen(path, seen).await {
            return false;
        }
        if self.backend == BackendId::Local {
            match self.real(path.clone()).await {
                Some(real) if !covers(&self.really_going, &real) => {}
                _ => return false,
            }
        }
        self.has_own_contents(path, going).await
    }

    /// Whether the file at `path` is no second name (hard link) of one of `going`.
    async fn has_own_contents(&self, path: &Path, going: &[usize]) -> bool {
        let Some(details) = self.ask(PATIENCE, self.vfs.details(path)).await else {
            return false;
        };
        // Only a file with more than one name has an id.
        let Some(id) = details.id else { return true };
        for path in going.iter().filter_map(|at| self.plan.stat.get(*at)) {
            let other = self.ask(PATIENCE, self.vfs.details(path)).await;
            if other.is_some_and(|details| details.id == Some(id)) {
                return false;
            }
        }
        !self.silent.load(Ordering::Relaxed)
    }

    /// Whether the folder of `path` lists it as `seen`: where a file asked for alone may tell its
    /// time otherwise than the listing the search went by (`LIST` prints minutes, `MDTM` seconds).
    async fn listed_as_seen(&self, path: &Path, seen: &SeenCopy) -> bool {
        if !matches!(
            self.backend,
            BackendId::Ftp { .. } | BackendId::Plugin { .. }
        ) {
            return false;
        }
        let (Some(folder), Some(name)) = (path.parent(), path.file_name()) else {
            return false;
        };
        let mut listed = self.listed.lock().await;
        if listed.as_ref().is_none_or(|(known, _)| known != folder) {
            let Some(entries) = self.ask(LISTING, self.vfs.list(folder)).await else {
                return false;
            };
            let by_name = entries
                .into_iter()
                .map(|entry| (entry.name.clone(), entry))
                .collect();
            *listed = Some((folder.to_path_buf(), by_name));
        }
        listed
            .as_ref()
            .and_then(|(_, entries)| entries.get(&*name.to_string_lossy()))
            .is_some_and(|now| {
                now.kind == EntryKind::File && now.size == seen.size && same_time(seen, now)
            })
    }

    /// The key of the local `path` with the links of its folder resolved, not its own: a delete
    /// takes the link. `None`: the folder did not answer.
    async fn real(&self, path: PathBuf) -> Option<PathBuf> {
        let (Some(folder), Some(name)) = (path.parent(), path.file_name()) else {
            return Some(self.key(&path));
        };
        let known = self
            .folders
            .lock_or_recover("last_copies.folders")
            .get(folder)
            .cloned();
        let resolved = match known {
            Some(resolved) => resolved,
            None => {
                let resolved = self
                    .ask(PATIENCE, tokio::fs::canonicalize(folder.to_path_buf()))
                    .await?;
                self.folders
                    .lock_or_recover("last_copies.folders")
                    .insert(folder.to_path_buf(), resolved.clone());
                resolved
            }
        };
        Some(self.key(&resolved.join(name)))
    }

    /// The answer of `question`; `None` for an error, for one that takes longer than `patience`,
    /// and for every one after that.
    async fn ask<T, E>(
        &self,
        patience: Duration,
        question: impl Future<Output = Result<T, E>>,
    ) -> Option<T> {
        if self.silent.load(Ordering::Relaxed) {
            return None;
        }
        match tokio::time::timeout(patience, question).await {
            Ok(answer) => answer.ok(),
            Err(_) => {
                self.silent.store(true, Ordering::Relaxed);
                None
            }
        }
    }
}

/// Whether `key` is one of `keys` or lies below one.
fn covers(keys: &HashSet<PathBuf>, key: &Path) -> bool {
    key.ancestors().any(|above| keys.contains(above))
}

/// Whether `now` has the time of `seen`. A time seen in whole seconds - a server's, an archive's,
/// an agent's - is compared in whole seconds.
fn same_time(seen: &SeenCopy, now: &Entry) -> bool {
    if seen.modified == now.modified {
        return true;
    }
    let since = |time: Option<SystemTime>| time?.duration_since(SystemTime::UNIX_EPOCH).ok();
    match (since(seen.modified), since(now.modified)) {
        (Some(seen), Some(now)) => seen.subsec_nanos() == 0 && seen.as_secs() == now.as_secs(),
        _ => false,
    }
}

#[cfg(test)]
#[path = "last_copies_tests.rs"]
mod tests;
