//! The counted folders a job of the queue writes into (RC-130-91). A folder's own time tells only
//! of what lies directly in it: a copy into `x/deep` leaves the time of `x` as it was. So the
//! jobs themselves say which counted folders lose their number - when one starts and when it is
//! over, however it ended, in both panels.
//!
//! The names are compared without upper and lower case, and an archive counts as the place its
//! file has: rather one number too few than an old one shown as the current one.

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{Arc, Weak},
};

use rc_ops::{JobChange, JobId, JobKind};
use rc_vfs::{BackendId, VfsPath};
use tokio::{
    sync::broadcast::{Receiver, error::RecvError},
    time::Instant,
};

use super::SIZES_EVERY;
use crate::{DirSize, Engine, EngineEvent, Inner, PanelId};

/// Stands for a file whose name the job alone knows; no file has it.
const SOME_FILE: &str = "?";

impl Engine {
    /// From the first count on, the jobs are followed.
    pub(super) fn follow_jobs(&self) {
        let events = {
            let mut state = self.state();
            if std::mem::replace(&mut state.counting.following, true) {
                return;
            }
            self.subscribe()
        };
        tokio::spawn(follow(Arc::downgrade(&self.inner), events));
    }

    /// Whether a panel has counted sizes, or counts.
    fn has_sizes(&self) -> bool {
        let state = self.state();
        PanelId::BOTH
            .into_iter()
            .any(|id| !state.panel(id).dir_sizes.is_empty())
    }

    /// Something was written or removed at `paths`: the counted folders of both panels that hold
    /// one of them lose their number; one being counted is noted as changed.
    pub(crate) fn sizes_changed(&self, paths: &[VfsPath]) {
        for id in PanelId::BOTH {
            let (dir, sizes) = {
                let state = self.state();
                let panel = state.panel(id);
                (panel.path.clone(), Arc::clone(&panel.dir_sizes))
            };
            if sizes.is_empty() {
                continue;
            }
            // Compared outside the lock.
            let touched = touched(&dir, &sizes, paths);
            if !touched.is_empty() && self.drop_sizes(id, &dir, &touched) {
                self.announce_sizes(id);
            }
        }
    }

    /// Takes the numbers of `names` off panel `id`, when it still shows `dir`. Whether one went.
    fn drop_sizes(&self, id: PanelId, dir: &VfsPath, names: &[String]) -> bool {
        let mut state = self.state();
        if state.panel(id).path != *dir {
            return false;
        }
        let mut gone = Vec::new();
        for name in names {
            match state.panel(id).dir_sizes.get(name) {
                Some(DirSize::Bytes(_)) => gone.push(name),
                Some(DirSize::Counting) => {
                    state.counting.panels[id.index()].note_change(name);
                }
                None => {}
            }
        }
        if gone.is_empty() {
            return false;
        }
        let panel = state.panel_mut(id);
        let sizes = Arc::make_mut(&mut panel.dir_sizes);
        for name in gone {
            sizes.remove(name);
        }
        panel.order_by_sizes();
        true
    }
}

/// Follows the jobs until the engine is gone. What ends in quick succession - one job per file of
/// a large selection - is looked up together, at most once per [`SIZES_EVERY`].
async fn follow(engine: Weak<Inner>, mut events: Receiver<EngineEvent>) {
    let mut paths = Vec::new();
    let mut due = Instant::now();
    loop {
        let event = tokio::select! {
            event = events.recv() => event,
            () = tokio::time::sleep_until(due), if !paths.is_empty() => {
                let Some(inner) = engine.upgrade() else {
                    return;
                };
                Engine { inner }.sizes_changed(&paths);
                paths.clear();
                due = Instant::now() + SIZES_EVERY;
                continue;
            }
        };
        let job = match event {
            Ok(EngineEvent::Job {
                job,
                change: JobChange::Started | JobChange::Finished { .. },
            }) => Some(job),
            Ok(_) => continue,
            Err(RecvError::Lagged(_)) => None,
            Err(RecvError::Closed) => return,
        };
        let Some(inner) = engine.upgrade() else {
            return;
        };
        let engine = Engine { inner };
        if engine.has_sizes() {
            let known = match job {
                Some(job) => engine.written_by(job),
                // Events were missed: without a job there was none of a job.
                None => engine.ops().jobs().is_empty().then(Vec::new),
            };
            match known {
                Some(written) => paths.extend(written),
                // Not known what was written: no number is sure.
                None => {
                    for id in PanelId::BOTH {
                        engine.forget_sizes(id);
                    }
                }
            }
        }
    }
}

impl Engine {
    /// Where job `job` writes; `None` when the queue does not know it any more.
    fn written_by(&self, job: JobId) -> Option<Vec<VfsPath>> {
        self.ops().job(job).ok().map(|job| written(&job.kind))
    }
}

/// Where a job of `kind` writes or removes something: entries, never the folder they are in,
/// except where the job alone knows their names.
fn written(kind: &JobKind) -> Vec<VfsPath> {
    let into = |sources: &[VfsPath], target: &VfsPath| -> Vec<VfsPath> {
        sources
            .iter()
            .map(|source| match source.path.file_name() {
                Some(name) => target.join(name),
                None => target.clone(),
            })
            .collect()
    };
    match kind {
        JobKind::Copy { sources, target } => into(sources, target),
        JobKind::Move { sources, target } => {
            let mut paths = into(sources, target);
            paths.extend_from_slice(sources);
            paths
        }
        JobKind::Delete { sources, .. } => sources.clone(),
        JobKind::Mkdir { path } => vec![path.clone()],
        JobKind::Rename { dir, steps, .. } => steps
            .iter()
            .flat_map(|step| [dir.join(&step.from), dir.join(&step.to)])
            .collect(),
        JobKind::CopyAs { target, .. } => vec![target.clone()],
        JobKind::MoveAs { source, target } => vec![source.clone(), target.clone()],
        JobKind::TestArchive { .. } | JobKind::Scan { .. } | JobKind::ChecksumVerify { .. } => {
            Vec::new()
        }
        // What an archive unpacks to is not known here: any folder of the target.
        JobKind::Extract { target, .. } => vec![target.clone()],
        JobKind::Pack {
            sources,
            target,
            settings,
            ..
        } => {
            let mut paths = vec![if settings.each_own_archive {
                target.join(SOME_FILE)
            } else {
                target.clone()
            }];
            if settings.delete_sources {
                paths.extend_from_slice(sources);
            }
            paths
        }
        JobKind::ChecksumCreate { dir, names, .. } => {
            names.iter().map(|name| dir.join(name)).collect()
        }
        JobKind::Split { target, .. } | JobKind::Combine { target, .. } => {
            vec![target.join(SOME_FILE)]
        }
        JobKind::ArchiveUpdate {
            archive,
            add,
            settings,
            ..
        } => {
            let mut paths = vec![archive.clone()];
            if settings.delete_sources {
                paths.extend_from_slice(add);
            }
            paths
        }
    }
}

/// The names in `sizes`, counted in `dir`, that hold one of `paths` or lie in one. Each path is
/// looked up by the folders above it, so many paths and many folders cost their sum.
fn touched(dir: &VfsPath, sizes: &BTreeMap<String, DirSize>, paths: &[VfsPath]) -> Vec<String> {
    // The archive the panel is in was written anew, or a folder above it was.
    let replaced = outwards(dir).skip(1).any(|outer| {
        paths.iter().any(|path| {
            same_tree(&path.backend, &outer.backend)
                && folded(&outer.path).starts_with(folded(&path.path))
        })
    });
    if replaced {
        return sizes.keys().cloned().collect();
    }
    let changed: HashSet<PathBuf> = paths
        .iter()
        .flat_map(outwards)
        .filter(|path| same_tree(&path.backend, &dir.backend))
        .map(|path| folded(&path.path))
        .collect();
    if changed.is_empty() {
        return Vec::new();
    }
    // Two names that differ in upper and lower case only go together.
    let mut folders: HashMap<PathBuf, Vec<&String>> = HashMap::new();
    for name in sizes.keys() {
        let path = folded(&dir.path.join(name));
        folders.entry(path).or_default().push(name);
    }
    let holding = changed
        .iter()
        .flat_map(|path| path.ancestors())
        .filter_map(|above| folders.get(above));
    let within = folders
        .iter()
        .filter(|(path, _)| path.ancestors().any(|above| changed.contains(above)))
        .map(|(_, names)| names);
    let names: HashSet<&String> = holding.chain(within).flatten().copied().collect();
    names.into_iter().cloned().collect()
}

/// `path`, and for one in an archive the archive's file, and so on outwards.
fn outwards(path: &VfsPath) -> impl Iterator<Item = &VfsPath> {
    std::iter::successors(Some(path), |path| match &path.backend {
        BackendId::Archive { outer, .. } => Some(&**outer),
        _ => None,
    })
}

/// Whether both name the same files; a server's as root are the login's (RC-120-78).
fn same_tree(one: &BackendId, other: &BackendId) -> bool {
    match (one, other) {
        (
            BackendId::Sftp { connection_id, .. },
            BackendId::Sftp {
                connection_id: again,
                ..
            },
        ) => connection_id == again,
        _ => one == other,
    }
}

fn folded(path: &Path) -> PathBuf {
    PathBuf::from(path.to_string_lossy().to_lowercase())
}

#[cfg(test)]
#[path = "touched_tests.rs"]
mod tests;
