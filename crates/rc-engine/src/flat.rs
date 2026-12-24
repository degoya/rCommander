//! A panel's flat view: files from a whole branch in one list, as Total Commander's branch view
//! (Ctrl+B, Ctrl+Shift+B for the selection) and its "Feed to listbox" of search hits show them.
//!
//! The panel keeps its folder as `path`; every entry is a file from below it (or anywhere, for
//! fed hits outside it), named by its path relative to the folder (`sub\file.txt`), so the
//! commands that join a name to the panel's folder - open, copy, move, delete, the viewer - reach
//! the real file without a mapping. Folders themselves are not listed. The list is filled in the
//! background (`commands/flat.rs`): the panel shows what was found so far, sorted in its order,
//! and stops at [`MAX_FLAT_ENTRIES`]; a panel that shows another directory ends the run.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{
        Arc, OnceLock,
        atomic::{AtomicU64, Ordering},
    },
    time::SystemTime,
};

use rc_vfs::{Entry, EntryKind};
use serde::{Deserialize, Serialize};

use crate::PanelState;

/// The files a flat view lists at most; it stops there and says it was cut.
pub const MAX_FLAT_ENTRIES: usize = 100_000;

/// What a flat view lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FlatSource {
    /// Every file below the panel's folder (Ctrl+B).
    Branch,
    /// Every file below the selected folders, and the selected files (Ctrl+Shift+B).
    Selection,
    /// Given paths, such as the hits of a search ("Feed to listbox").
    Paths,
    /// The groups of a duplicate search, each path with its group (RC-100-98).
    Duplicates,
}

/// A panel's flat view as commands report it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FlatView {
    pub source: FlatSource,
    /// Still reading: more entries may arrive.
    pub loading: bool,
    /// Stopped at [`MAX_FLAT_ENTRIES`].
    pub truncated: bool,
    /// Folders and files that could not be read.
    pub skipped: u64,
    /// What the view reads, kept so a refresh reads it again.
    #[serde(skip)]
    pub(crate) plan: Arc<FlatPlan>,
    /// The run that fills the view; a run whose number the panel no longer shows stops.
    #[serde(skip)]
    pub(crate) run: u64,
}

/// A file of a duplicate result as the search compared it (RC-130-53): what a delete holds the
/// copies that stay against.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeenCopy {
    pub size: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modified: Option<SystemTime>,
}

impl SeenCopy {
    /// `entry` as it is now.
    #[must_use]
    pub fn of(entry: &Entry) -> Self {
        Self {
            size: entry.size,
            modified: entry.modified,
        }
    }
}

/// What a flat view reads, all paths of the panel's backend.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct FlatPlan {
    /// Folders whose files, at every depth, are listed.
    pub(crate) walk: Vec<PathBuf>,
    /// Entries listed as they are: selected files, fed paths.
    pub(crate) stat: Vec<PathBuf>,
    /// The duplicate group of each of `stat`, when it holds a duplicate result; else empty.
    pub(crate) groups: Vec<u32>,
    /// Each of `groups`' files as the search compared it; one fed without that, as the view
    /// first finds it. A refresh changes none (RC-130-53).
    pub(crate) seen: Vec<OnceLock<SeenCopy>>,
}

impl FlatPlan {
    /// The group of each entry of a duplicate result shown in `root`, by the entry's name.
    pub(crate) fn groups_by_name(&self, root: &Path) -> HashMap<String, u32> {
        self.stat
            .iter()
            .zip(&self.groups)
            .map(|(path, group)| (flat_name(root, path), *group))
            .collect()
    }

    /// Adds `path` to the entries listed as they are; a file of a duplicate result with its group
    /// and as the search compared it.
    pub(crate) fn feed(&mut self, path: PathBuf, group: Option<u32>, seen: Option<SeenCopy>) {
        self.stat.push(path);
        if let Some(group) = group {
            self.groups.push(group);
            self.seen
                .push(seen.map_or_else(OnceLock::new, OnceLock::from));
        }
    }

    /// The view found `entry` at place `at`: noted unless that place is known already.
    pub(crate) fn note(&self, at: usize, entry: &Entry) {
        if let Some(seen) = self.seen.get(at)
            && entry.kind == EntryKind::File
        {
            let _ = seen.set(SeenCopy::of(entry));
        }
    }
}

impl PanelState {
    /// The name the file at `path` has in this panel: in a flat view the one the view gives it,
    /// in a folder its own when it lies directly in it, else `None`.
    #[must_use]
    pub fn name_of(&self, path: &Path) -> Option<String> {
        if self.flat.is_some() {
            return Some(flat_name(&self.path.path, path));
        }
        if path.parent() != Some(self.path.path.as_path()) {
            return None;
        }
        path.file_name()
            .map(|name| name.to_string_lossy().into_owned())
    }
}

/// A new run's number.
pub(crate) fn next_run() -> u64 {
    static RUNS: AtomicU64 = AtomicU64::new(1);
    RUNS.fetch_add(1, Ordering::Relaxed)
}

/// The name `path` has in a flat view of `root`: relative to it when it lies below it, else the
/// whole path (a fed hit from another start folder).
pub(crate) fn flat_name(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .ok()
        .filter(|relative| !relative.as_os_str().is_empty())
        .unwrap_or(path)
        .to_string_lossy()
        .into_owned()
}

#[cfg(test)]
#[path = "flat_tests.rs"]
mod tests;
