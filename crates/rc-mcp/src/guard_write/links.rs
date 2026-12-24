//! Links to folders in what a call copies, moves, renames or makes (RC-120-97), judged by what
//! the job does with each (`rc_ops::CopyLinks`):
//!
//! - Copied as the folder it leads to, its contents land below the target and are judged there.
//!   Each folder behind a link is read whole once: what is protected inside it is so under any
//!   name. Under a further name only the folders are entered whose names could make up a
//!   protected chain together with what is above them, or that are at the target already
//!   ([`Walk::enters`]) - so neither a circle of links nor many links to one folder multiply the
//!   work.
//! - Kept as a link, it is judged by its name ([`leads_into_a_chain`]): a `.git` that leads
//!   elsewhere would be a second way to write what Git runs. A link that has such a name at its
//!   source already gains nothing by it, but by what lies behind it now. What it leads to does not
//!   matter: a link to a file is judged as one to a folder is.
//!
//! What cannot be judged - a link to another machine, which is never opened, or more behind the
//! links than [`MOST`] entries - is refused, not guessed.

use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

use rc_engine::{VfsPath, shown_path};
use rmcp::model::CallToolResult;

use super::{
    WriteGuard, is_local,
    linked::names_a_repository,
    places::{in_a_chain, judge_holding, leads_into_a_chain},
    trees::real_path,
};
use crate::{answer::error_result, guard::on_another_machine};

/// The most entries behind links one call judges.
const MOST: usize = 500_000;

/// How often a walk goes through one folder on one way: more than the longest protected chain
/// has names, so a chain put together by going round a circle is still seen.
const ROUNDS: usize = 4;

/// What becomes of the links to folders in a tree.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Links {
    /// Left alone: the call follows none and makes none.
    Listed,
    /// Made anew or renamed: links still.
    Kept,
    /// Copied as the folders they lead to.
    Followed,
    /// Renamed on their own file system, followed to another one.
    Moved,
}

/// The entries of a tree, by their paths relative to its folder.
#[derive(Default)]
pub(super) struct Tree {
    /// The folder's own entries, links among them.
    pub(super) own: Vec<PathBuf>,
    /// The entries behind links.
    pub(super) behind: Vec<PathBuf>,
    /// The links that stay links; the empty path is the folder itself.
    pub(super) kept: Vec<PathBuf>,
    /// The files named `.git`; the empty path when the source is no folder but a file.
    pub(super) git_files: Vec<PathBuf>,
    /// The first link whose contents cannot be judged.
    pub(super) unjudged: Option<PathBuf>,
}

/// Where a link leads.
enum Behind {
    Folder(PathBuf),
    File,
    /// Nowhere yet.
    Nothing,
    AnotherMachine,
}

/// Whether the entry at `at` is a file, itself or behind a link; nothing on another machine is
/// opened to see.
pub(super) async fn is_a_file(at: &Path) -> bool {
    if on_another_machine(at) {
        return false;
    }
    match tokio::fs::symlink_metadata(at).await {
        Ok(found) if found.is_symlink() => matches!(behind(at).await, Behind::File),
        Ok(found) => !found.is_dir(),
        Err(_) => false,
    }
}

async fn behind(link: &Path) -> Behind {
    let Ok(stored) = tokio::fs::read_link(link).await else {
        return Behind::Nothing;
    };
    if on_another_machine(&stored) {
        return Behind::AnotherMachine;
    }
    let Ok(real) = tokio::fs::canonicalize(link).await else {
        return Behind::Nothing;
    };
    if on_another_machine(&real) {
        return Behind::AnotherMachine;
    }
    match tokio::fs::metadata(&real).await {
        Ok(found) if found.is_dir() => Behind::Folder(real),
        Ok(_) => Behind::File,
        Err(_) => Behind::Nothing,
    }
}

/// Whether a rename moves the entry `at` to `dest`: both are on one file system.
#[cfg(unix)]
async fn on_one_volume(at: &Path, dest: &Path) -> bool {
    use std::os::unix::fs::MetadataExt as _;

    let Ok(entry) = tokio::fs::symlink_metadata(at).await else {
        return false;
    };
    for folder in dest.ancestors() {
        if let Ok(found) = tokio::fs::metadata(folder).await {
            return found.dev() == entry.dev();
        }
    }
    false
}

/// Whether a rename moves the entry `at` to `dest`: both are on one drive.
#[cfg(not(unix))]
async fn on_one_volume(at: &Path, dest: &Path) -> bool {
    let Some(folder) = at.parent() else {
        return false;
    };
    let real = tokio::fs::canonicalize(folder).await.ok();
    real.is_some_and(|real| real.components().next() == dest.components().next())
}

/// A folder still to be read.
struct Step {
    rel: PathBuf,
    dir: PathBuf,
    /// Every folder below is entered, not only those that could make up a chain.
    whole: bool,
    /// The folders the links on the way here led to.
    way: Vec<PathBuf>,
}

/// One reading of a local tree against the place `dest` it goes to.
pub(super) struct Walk<'a> {
    guard: &'a WriteGuard,
    dest: &'a VfsPath,
    /// Where `dest` really is; `None` when it is not on this machine.
    real: Option<PathBuf>,
    links: Links,
    most: usize,
}

impl<'a> Walk<'a> {
    pub(super) async fn new(guard: &'a WriteGuard, dest: &'a VfsPath, links: Links) -> Self {
        Self {
            guard,
            dest,
            real: real_path(dest).await,
            links,
            most: MOST,
        }
    }

    #[cfg(all(test, unix))]
    pub(super) fn with_most(mut self, most: usize) -> Self {
        self.most = most;
        self
    }

    /// The tree of the local folder `source`; nothing when it is no folder.
    pub(super) async fn of(&self, source: &Path) -> Tree {
        let mut tree = Tree::default();
        let own = tokio::fs::canonicalize(source).await.ok();
        if self.links != Links::Listed
            && tokio::fs::symlink_metadata(source)
                .await
                .is_ok_and(|found| found.is_symlink())
            && self.keeps(source).await
        {
            tree.kept.push(PathBuf::new());
        }
        if is_a_file(source).await {
            tree.git_files.push(PathBuf::new());
        }
        let mut read: HashSet<PathBuf> = own.iter().cloned().collect();
        let mut stack = vec![Step {
            rel: PathBuf::new(),
            dir: source.to_path_buf(),
            whole: true,
            way: Vec::new(),
        }];
        while let Some(step) = stack.pop() {
            let Ok(mut entries) = tokio::fs::read_dir(&step.dir).await else {
                continue;
            };
            while let Ok(Some(entry)) = entries.next_entry().await {
                let rel = step.rel.join(entry.file_name());
                let kind = entry.file_type().await.ok();
                if kind.is_some_and(|kind| kind.is_dir()) {
                    if step.whole || self.enters(&rel).await {
                        stack.push(Step {
                            rel: rel.clone(),
                            dir: entry.path(),
                            whole: step.whole,
                            way: step.way.clone(),
                        });
                    }
                } else if self.links != Links::Listed && kind.is_some_and(|kind| kind.is_symlink())
                {
                    let next = self
                        .link(&entry.path(), &rel, &step, &mut read, &mut tree)
                        .await;
                    stack.extend(next);
                }
                if names_a_repository(&rel) && is_a_file(&entry.path()).await {
                    tree.git_files.push(rel.clone());
                }
                if step.way.is_empty() {
                    tree.own.push(rel);
                } else {
                    tree.behind.push(rel);
                }
            }
            if tree.behind.len() > self.most {
                tree.unjudged = Some(step.rel);
            }
            if tree.unjudged.is_some() {
                break;
            }
        }
        tree
    }

    /// Whether the link at `at` is a link at the target too.
    async fn keeps(&self, at: &Path) -> bool {
        match (self.links, &self.real) {
            (Links::Kept, _) => true,
            (Links::Moved, Some(dest)) => on_one_volume(at, dest).await,
            _ => false,
        }
    }

    /// The link `rel` of the folder `step`, put down in `tree`; the folder behind it when that
    /// is to be read.
    async fn link(
        &self,
        at: &Path,
        rel: &Path,
        step: &Step,
        read: &mut HashSet<PathBuf>,
        tree: &mut Tree,
    ) -> Option<Step> {
        let leads = behind(at).await;
        let kept = self.keeps(at).await;
        if kept {
            tree.kept.push(rel.to_path_buf());
        }
        let folder = match leads {
            Behind::Folder(folder) => folder,
            Behind::AnotherMachine if !kept => {
                tree.unjudged.get_or_insert_with(|| rel.to_path_buf());
                return None;
            }
            _ => return None,
        };
        if step.way.iter().filter(|been| **been == folder).count() >= ROUNDS {
            return None;
        }
        // Behind a link that stays one only what its name makes a protected chain counts.
        let whole = !kept && read.insert(folder.clone());
        let enter = whole
            || if kept {
                rel.file_name()
                    .is_some_and(|name| in_a_chain(Path::new(name)))
            } else {
                self.enters(rel).await
            };
        enter.then(|| {
            let mut way = step.way.clone();
            way.push(folder.clone());
            Step {
                rel: rel.to_path_buf(),
                dir: folder,
                whole,
                way,
            }
        })
    }

    /// Whether what lies in the folder `rel` may be protected at the target although it is not
    /// by itself: the folder has a name of a protected chain, lies above the program's or the
    /// data folder there, or is there already and may lead elsewhere.
    async fn enters(&self, rel: &Path) -> bool {
        if rel
            .file_name()
            .is_some_and(|name| in_a_chain(Path::new(name)))
        {
            return true;
        }
        let guard = self.guard;
        if std::iter::once(&self.dest.path)
            .chain(self.real.as_ref())
            .any(|base| {
                judge_holding(&base.join(rel), &guard.data_dirs, &guard.program_dirs).is_some()
            })
        {
            return true;
        }
        match &self.real {
            Some(real) => tokio::fs::metadata(real.join(rel))
                .await
                .is_ok_and(|found| found.is_dir()),
            None => false,
        }
    }
}

/// The refusal of a tree with a link that cannot be judged.
pub(super) fn refusal_unjudged(source: &VfsPath, rel: &Path) -> CallToolResult {
    error_result(
        "protected_target",
        &format!(
            "what lies behind the links in {} cannot be judged (at {}): MCP does not copy or \
             move it. A person can do it in rCommander.",
            shown_path(source).display(),
            rel.display()
        ),
    )
}

/// The refusal of a link at `at`.
fn refusal_link(at: &VfsPath, reason: &str) -> CallToolResult {
    error_result(
        "protected_target",
        &format!(
            "a link at {} would be a way into {reason}: MCP never makes one. A \
             person can do it in rCommander.",
            shown_path(at).display()
        ),
    )
}

impl WriteGuard {
    /// Why no link may be at `at`, as written or as its folder really is.
    async fn leads_in(&self, at: &VfsPath) -> Option<&'static str> {
        // The link's own place: what it leads to is not asked, also when it is there already.
        let real = match (at.path.parent(), at.path.file_name()) {
            (Some(folder), Some(name)) => {
                let folder = VfsPath {
                    backend: at.backend.clone(),
                    path: folder.to_path_buf(),
                };
                real_path(&folder).await.map(|folder| folder.join(name))
            }
            _ => None,
        };
        std::iter::once(&at.path)
            .chain(real.as_ref())
            .find_map(|path| self.leads(path))
    }

    /// Why no link may be at `path`, by its name.
    pub(super) fn leads(&self, path: &Path) -> Option<&'static str> {
        leads_into_a_chain(path)
            .or_else(|| judge_holding(path, &self.data_dirs, &self.program_dirs))
    }

    /// The refusal of a new link at `link` leading to `target`, whatever that is now. A `hard`
    /// link to a local file is that file under one more name and leads nowhere; a repository's
    /// `.git` file gets no further name (`linked.rs`).
    pub(crate) async fn refuse_link(
        &self,
        link: &VfsPath,
        target: &VfsPath,
        hard: bool,
    ) -> Option<CallToolResult> {
        if is_local(target)
            && is_a_file(&target.path).await
            && let Some(refusal) = self.refuse_file(target).await
        {
            return Some(refusal);
        }
        if hard
            && is_local(target)
            && !on_another_machine(&target.path)
            && tokio::fs::symlink_metadata(&target.path)
                .await
                .is_ok_and(|found| found.is_file())
        {
            return self.refuse_file(link).await;
        }
        let reason = self.leads_in(link).await?;
        Some(refusal_link(link, reason))
    }

    /// The refusal of the first of the links `kept` below `source` that gets a name at `dest`
    /// that leads into a protected chain and has none at `source`.
    pub(super) async fn refuse_kept(
        &self,
        source: &VfsPath,
        dest: &VfsPath,
        kept: &[PathBuf],
    ) -> Option<CallToolResult> {
        for rel in kept {
            let (from, to) = if rel.as_os_str().is_empty() {
                (source.clone(), dest.clone())
            } else {
                (source.join(rel), dest.join(rel))
            };
            if let Some(reason) = self.leads_in(&to).await
                && self.leads_in(&from).await.is_none()
            {
                return Some(refusal_link(&to, reason));
            }
        }
        None
    }
}
