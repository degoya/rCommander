//! A repository's `.git` that is a file (RC-130-32): a linked worktree and a submodule have one,
//! and it names the repository whose configuration and hooks Git uses there. No MCP call writes,
//! copies, unpacks, links or renames a file to that name; a folder of that name is judged by what
//! it holds, as ever.

use std::path::{Path, PathBuf};

use rc_engine::{VfsPath, shown_path};
use rmcp::model::CallToolResult;

use super::{WriteGuard, is_local, links::is_a_file, refusal, trees::real_path};
use crate::{
    answer::error_result,
    guard::{as_windows_opens, lowered, on_another_machine},
};

/// What a file named `.git` is.
const GIT_FILE: &str = "a file that names a Git repository";

/// Whether the last name of `path`, as given or as Windows opens it, is `.git`.
pub(super) fn names_a_repository(path: &Path) -> bool {
    let named = |path: &Path| lowered(path).last().is_some_and(|name| name == ".git");
    named(path) || as_windows_opens(path).is_some_and(|opened| named(&opened))
}

/// The refusal of the first of the files `rels` that gets the name `.git` below `root`; the
/// empty path is `root` itself.
pub(super) fn refusal_git_file(root: &VfsPath, rels: &[PathBuf]) -> Option<CallToolResult> {
    rels.iter().find_map(|rel| {
        let at = if rel.as_os_str().is_empty() {
            root.clone()
        } else {
            root.join(rel)
        };
        names_a_repository(&at.path).then(|| refusal(&at, GIT_FILE))
    })
}

/// The refusal of renaming the entry `at`, called `old` first, to `new` when that makes a file a
/// `.git` that was none. An entry on a server or on another machine is not looked at, so it is
/// taken for a file.
pub(super) async fn refuse_as_git_file(
    at: &VfsPath,
    old: &VfsPath,
    new: &VfsPath,
) -> Option<CallToolResult> {
    if !names_a_repository(&new.path) || names_a_repository(&old.path) {
        return None;
    }
    let seen = is_local(at) && !on_another_machine(&at.path);
    if seen && !is_a_file(&at.path).await {
        return None;
    }
    Some(error_result(
        "protected_target",
        &format!(
            "{} would become {GIT_FILE}: MCP never renames it so. A person can do it in \
             rCommander.",
            shown_path(old).display()
        ),
    ))
}

impl WriteGuard {
    /// [`WriteGuard::judge`] of a file.
    pub(super) fn judge_file(&self, path: &Path) -> Option<&'static str> {
        self.judge(path)
            .or_else(|| names_a_repository(path).then_some(GIT_FILE))
    }

    /// [`WriteGuard::refuse`] of a file at `at`.
    pub(crate) async fn refuse_file(&self, at: &VfsPath) -> Option<CallToolResult> {
        let real = real_path(at).await;
        real.iter()
            .chain(std::iter::once(&at.path))
            .find_map(|path| self.judge_file(path))
            .map(|reason| refusal(at, reason))
    }
}

#[cfg(test)]
#[path = "linked_tests.rs"]
mod tests;
