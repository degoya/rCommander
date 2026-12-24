//! What the write guard (`guard_write.rs`) knows of the trees a call writes: the entries below
//! a source, a local folder's or an archive's, and where the folders below a target really are.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

use rc_engine::{Command, Engine, EntryKind, Outcome, PanelId, VfsPath, archive_file};
use rmcp::model::CallToolResult;

use super::{
    is_local,
    linked::names_a_repository,
    links::{Tree, Walk},
};
use crate::answer::{error_result, refused};

/// Where `at` really is on the local backend: its longest existing part with links and junctions
/// resolved, the rest appended; `None` on another backend, on another machine (never opened,
/// [`crate::guard::on_another_machine`]) or when no part of it exists.
pub(super) async fn real_path(at: &VfsPath) -> Option<PathBuf> {
    if !is_local(at) || crate::guard::on_another_machine(&at.path) {
        return None;
    }
    let mut existing = at.path.as_path();
    let mut rest = Vec::new();
    loop {
        if let Ok(real) = tokio::fs::canonicalize(existing).await {
            return Some(rest.iter().rev().fold(real, |path, name| path.join(name)));
        }
        rest.push(existing.file_name()?);
        existing = existing.parent()?;
    }
}

/// [`real_path`] of a local path, for a caller on the blocking pool.
pub(super) fn real_now(path: &Path) -> Option<PathBuf> {
    if crate::guard::on_another_machine(path) {
        return None;
    }
    let mut existing = path;
    let mut rest = Vec::new();
    loop {
        if let Ok(real) = std::fs::canonicalize(existing) {
            return Some(rest.iter().rev().fold(real, |path, name| path.join(name)));
        }
        rest.push(existing.file_name()?);
        existing = existing.parent()?;
    }
}

/// Where the folders below a target really are (RC-120-89): a folder that is there may be a
/// link or a junction, and a copy merges into what it leads to. Each folder is looked up once,
/// and nothing is looked up below one that is not there yet - a copy into a new folder costs no
/// more than one look per folder at its top.
pub(super) struct RealFolders {
    root: PathBuf,
    /// By the path below the target: where the folder is, and whether it exists.
    known: HashMap<PathBuf, (PathBuf, bool)>,
}

impl RealFolders {
    /// The folders below the target that really is `root`.
    pub(super) fn new(root: PathBuf) -> Self {
        Self {
            known: HashMap::from([(PathBuf::new(), (root.clone(), true))]),
            root,
        }
    }

    /// Where the folder `dir`, a path below the target, really is.
    pub(super) async fn of(&mut self, dir: &Path) -> &Path {
        let unknown: Vec<&Path> = dir
            .ancestors()
            .take_while(|folder| !self.known.contains_key(*folder))
            .collect();
        for folder in unknown.into_iter().rev() {
            let parent = folder.parent().and_then(|parent| self.known.get(parent));
            let found = match (parent, folder.file_name()) {
                (Some((parent, exists)), Some(name)) => {
                    let at = parent.join(name);
                    let real = if *exists {
                        tokio::fs::canonicalize(&at).await.ok()
                    } else {
                        None
                    };
                    match real {
                        Some(real) => (real, true),
                        None => (at, false),
                    }
                }
                // No plain path below the target: judged as written.
                _ => (self.root.join(folder), false),
            };
            self.known.insert(folder.to_path_buf(), found);
        }
        self.known
            .get(dir)
            .map_or(self.root.as_path(), |(at, _)| at.as_path())
    }
}

/// The entries below `source`: a local folder's with its links as `walk` reads them, an archive's
/// folder's as the panel showing the archive lists it. Nothing below a file, and nothing of a
/// folder on a server, a device or in a plugin's tree, which is judged by its own name (R-INJECT in
/// `docs/security/mcp.md`). An archive that cannot be listed is answered with the engine's
/// error, as an unpack is.
pub(super) async fn source_tree(
    engine: &Engine,
    source: &VfsPath,
    walk: &Walk<'_>,
) -> Result<Tree, CallToolResult> {
    if is_local(source) {
        return Ok(walk.of(&source.path).await);
    }
    if archive_file(source).is_none() {
        return Ok(Tree::default());
    }
    // Only a panel inside an archive leads to a source there.
    let Some(panel) = PanelId::BOTH
        .into_iter()
        .find(|&panel| engine.mcp_folder(panel).backend == source.backend)
    else {
        return Err(panel_changed());
    };
    archive_tree(engine, Some(panel), Archive::Shown(source)).await
}

/// The refusal of a copy out of an archive no panel shows any more.
fn panel_changed() -> CallToolResult {
    error_result(
        "panel_changed",
        "no panel shows the archive any more, so what would be copied out of it cannot be \
         judged; nothing was done",
    )
}

/// The paths of every entry below the local folder `dir`, relative to it; nothing when it is
/// no folder. Links are listed, not entered.
pub(super) async fn local_tree(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut stack = vec![PathBuf::new()];
    while let Some(rel) = stack.pop() {
        let Ok(mut entries) = tokio::fs::read_dir(dir.join(&rel)).await else {
            continue;
        };
        while let Ok(Some(entry)) = entries.next_entry().await {
            let path = rel.join(entry.file_name());
            if entry.file_type().await.is_ok_and(|kind| kind.is_dir()) {
                stack.push(path.clone());
            }
            found.push(path);
        }
    }
    found
}

/// The archive, or the folder in one, that [`archive_tree`] lists.
#[derive(Clone, Copy)]
pub(super) enum Archive<'a> {
    /// The whole archive file of this name, relative to the panel.
    File(&'a str),
    /// This folder of the archive the panel shows.
    Shown(&'a VfsPath),
}

/// Every entry below `archive`, by its path relative to it, listed as `archives_list` lists
/// them; nothing below an entry that is a file.
pub(super) async fn archive_tree(
    engine: &Engine,
    panel: Option<PanelId>,
    archive: Archive<'_>,
) -> Result<Tree, CallToolResult> {
    let (file, root) = match archive {
        Archive::File(file) => (Some(file), Path::new("")),
        Archive::Shown(folder) => (None, folder.path.as_path()),
    };
    let mut found = Tree::default();
    let mut stack = vec![PathBuf::new()];
    while let Some(rel) = stack.pop() {
        let dir = root.join(&rel);
        let list = Command::ArchiveList {
            panel,
            path: file.map(str::to_owned),
            dir: (!dir.as_os_str().is_empty()).then(|| dir.to_string_lossy().into_owned()),
        };
        // Boxed: the guard's future would otherwise hold the whole dispatch inline.
        let entries = match Box::pin(engine.dispatch_mcp(list)).await {
            Ok(Outcome::ArchiveListing { path, entries, .. }) => {
                // The panel went into another archive meanwhile: nothing judged of this one.
                if let Archive::Shown(folder) = archive
                    && folder.backend != path.backend
                {
                    return Err(panel_changed());
                }
                entries
            }
            Ok(_) => break,
            Err(error) if rel.as_os_str().is_empty() && error.code() == "not_a_directory" => {
                found.git_files.push(PathBuf::new());
                break;
            }
            // As `respond` answers an engine error.
            Err(error) => return Err(refused(&error)),
        };
        for item in entries {
            let path = rel.join(&item.entry.name);
            if item.entry.kind == EntryKind::Dir {
                stack.push(path.clone());
            } else if names_a_repository(&path) {
                found.git_files.push(path.clone());
            }
            found.own.push(path);
        }
    }
    Ok(found)
}
