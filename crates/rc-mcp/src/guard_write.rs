//! The write-target guard (RC-080-09): places no MCP call writes to, whatever the policy.
//!
//! [`protected_target`] names rCommander's data folder (the database, a staged restore and its
//! mark, the instance file, the backup folder and the update's folder inside it), the program's
//! own folder (RC-110-19: a file planted beside the program runs or is loaded at the next start),
//! the folders an update keeps beside the program (`.update-*`, `.previous`, `.trash`,
//! `.failed-*`, RC-100-06), rCommander's own file names anywhere
//! (`rc_db::is_database_file_name`, `mcp-instance.json`, and the portable mode's marker
//! `rcommander.portable`, which would start the next run on an empty data folder), every `.ssh` folder (`authorized_keys`,
//! `config` - locally and on a server), the autostart folders (Windows' `Start Menu\Programs\
//! Startup` of the user and of all users, `~/.config/autostart`, systemd's user units in
//! `~/.config/systemd/user`, launchd's `Library/LaunchAgents` and `Library/LaunchDaemons` on
//! macOS), the programs installed per user on Windows (`%LOCALAPPDATA%\Programs`, where a
//! planted library is loaded beside a program; RC-110-58), shells' start-up files (`.bashrc`, `.profile`, `.bash_logout`,
//! fish's `config.fish`, PowerShell's `profile.ps1`, ...), and what a tool runs on its own: Git's
//! hooks (`.git/hooks`) and its configuration (`.gitconfig`, which names programs Git starts),
//! and an editor's tasks (`.vscode/tasks.json`; the owner's list of 2026-10-28, RC-080-42). A
//! file written there replaces the database at the next start, runs at the next login or the
//! next commit, or decides who may log in - writing would amount to running a program without
//! the `exec` question. Every tool that writes asks about
//! each place before the engine is called and refuses with `protected_target`: a refusal, not a
//! question; a person does it in the window.
//!
//! A place is judged as written and as it really is on the local backend (the links and
//! junctions of its existing part followed), names ignoring case and as Windows opens them
//! (`guard.rs`). What a copy or an unpack writes below its target is judged entry by entry: a
//! local folder's tree and a folder's in an archive ([`WriteGuard::refuse_copy`], RC-120-89) and
//! an archive's entries ([`WriteGuard::refuse_unpack`]); a folder on a server is judged by its
//! own name. A folder already below the target is judged where it really is as well: a link
//! there leads the copy elsewhere (RC-120-89). What a queued job copies, unpacks
//! or combines is judged once more, entry by entry, right before it is written ([`job_judge`]). Links to folders in what is
//! copied, moved or renamed are judged by what the job does with them, and a new link by
//! its name (RC-120-97, `links.rs`).
//!
//! A `.git` may be a folder and no file: as a file it names the repository its folder belongs to,
//! a linked worktree's or a submodule's, and with it the configuration and the hooks Git uses
//! there (RC-130-32, `linked.rs`).
//!
//! The same places are no source of a move or a rename (RC-110-19): taking the program, a file
//! of the data folder, an autostart entry or a shell's start-up file away breaks or changes the
//! next start as writing there does, and makes room for another file under the old name. A
//! folder that holds such a place is refused as well ([`WriteGuard::refuse_taking`]); a rename
//! is judged by names alone ([`WriteGuard::refuse_renaming`]: the entry, and a folder above the
//! program's or the data folder), and a local folder that takes a name of a protected chain by
//! what it would bring there ([`WriteGuard::refuse_renamed`], RC-120-89); a move also by the
//! entries below a local folder. Deleting is not judged here: every deleting tool is `destructive`, so a person is asked and the
//! question names the entries; copying and reading are the read guard's (`guard.rs`).

use std::path::{Path, PathBuf};

use rc_db::Db;
use rc_engine::{CopyLinks, Engine, PanelId, VfsPath, Written, shown_path};
use rmcp::model::CallToolResult;

use crate::{RcMcpServer, answer::error_result};

mod linked;
mod links;
mod places;
mod renamed;
mod trees;

use linked::refusal_git_file;
use links::{Links, Walk, refusal_unjudged};
pub(crate) use places::program_dirs;
pub use places::protected_target;
use places::{default_data_dirs, judge_all, judge_holding, with_real};
#[cfg(test)]
use places::{judge, program_dirs_of};
pub(crate) use renamed::job_renames;
use trees::{Archive, RealFolders, archive_tree, local_tree, real_now, real_path, source_tree};

/// Whether `at` is on the local backend.
fn is_local(at: &VfsPath) -> bool {
    at.backend == VfsPath::local(PathBuf::new()).backend
}

/// The refusal of a write at `at`.
fn refusal(at: &VfsPath, reason: &str) -> CallToolResult {
    error_result(
        "protected_target",
        &format!(
            "{} is or lies in {reason}: MCP never writes there. A person can do it in rCommander.",
            shown_path(at).display()
        ),
    )
}

/// The refusal of a move or rename that would take `at` away, as [`WriteGuard::refuse_taking`]
/// judges it: `holds` when `at` is not in the place named by `reason` but a folder holding it.
fn refusal_taken(at: &VfsPath, reason: &str, holds: bool) -> CallToolResult {
    let shown = shown_path(at);
    let shown = shown.display();
    let text = if holds {
        format!(
            "{shown} holds {reason}: MCP never moves or renames it away. A person can do it in \
             rCommander."
        )
    } else {
        format!(
            "{shown} is or lies in {reason}: MCP never moves or renames anything away from \
             there. A person can do it in rCommander."
        )
    };
    error_result("protected_target", &text)
}

/// The place a call writes to that is named relative to the other panel: `target` resolved
/// against the other panel's directory, or that directory when it is omitted - inside
/// `Engine::pin_mcp_panels` the folder pinned, the one the command resolves against too
/// (RC-080-42).
pub(crate) fn other_panel_target(
    engine: &Engine,
    panel: Option<PanelId>,
    target: Option<&str>,
) -> VfsPath {
    let other = panel.unwrap_or_else(|| engine.active_panel()).other();
    match target {
        Some(target) => engine.resolve_target(Some(other), target),
        None => engine.mcp_folder(other),
    }
}

/// The guard of one call: the default data folder, the folder of the database the server runs
/// on and the program's folder.
pub(crate) struct WriteGuard {
    data_dirs: Vec<PathBuf>,
    program_dirs: Vec<PathBuf>,
}

impl WriteGuard {
    pub(crate) fn new(db: &Db, program_dirs: &[PathBuf]) -> Self {
        let mut data_dirs = default_data_dirs().to_vec();
        if let Some(dir) = db.path().and_then(Path::parent) {
            data_dirs.extend(with_real(dir.to_path_buf()));
        }
        Self {
            data_dirs,
            program_dirs: program_dirs.to_vec(),
        }
    }

    /// [`judge_all`] against this guard's folders.
    fn judge(&self, path: &Path) -> Option<&'static str> {
        judge_all(path, &self.data_dirs, &self.program_dirs)
    }

    /// Why nothing may be written at `at`: as it really is, then as written.
    pub(crate) async fn refuses(&self, at: &VfsPath) -> Option<&'static str> {
        if let Some(real) = real_path(at).await
            && let Some(reason) = self.judge(&real)
        {
            return Some(reason);
        }
        self.judge(&at.path)
    }

    /// [`WriteGuard::refuses`] as a tool's answer.
    pub(crate) async fn refuse(&self, at: &VfsPath) -> Option<CallToolResult> {
        let reason = self.refuses(at).await?;
        Some(refusal(at, reason))
    }

    /// The refusal of the first of `places` that is protected.
    pub(crate) async fn refuse_any(
        &self,
        places: impl IntoIterator<Item = VfsPath>,
    ) -> Option<CallToolResult> {
        for at in places {
            if let Some(refusal) = self.refuse(&at).await {
                return Some(refusal);
            }
        }
        None
    }

    /// [`WriteGuard::refuse`] for `dest`, the copy of `source`, and for every entry below a
    /// folder `source`, local or in an archive, as it lands below `dest`. A link to a folder goes
    /// as `ops.copy_links` says (RC-120-97, `links.rs`).
    pub(crate) async fn refuse_copy(
        &self,
        engine: &Engine,
        source: &VfsPath,
        dest: &VfsPath,
    ) -> Option<CallToolResult> {
        let links = match engine.copy_links().await {
            CopyLinks::Contents => Links::Followed,
            CopyLinks::Link | CopyLinks::Skip => Links::Kept,
        };
        self.refuse_transfer(engine, source, dest, links, false)
            .await
    }

    /// [`WriteGuard::refuse_copy`] for a job saved earlier, whose links go as it was saved with:
    /// judged as followed, the way that brings the most below `dest`.
    pub(crate) async fn refuse_saved_copy(
        &self,
        engine: &Engine,
        source: &VfsPath,
        dest: &VfsPath,
    ) -> Option<CallToolResult> {
        self.refuse_transfer(engine, source, dest, Links::Followed, false)
            .await
    }

    /// [`WriteGuard::refuse_copy`] for a call that writes at each entry of `source` as it would
    /// lie below `dest` and follows no link: a synchronization, a whole tree's attributes.
    pub(crate) async fn refuse_tree(
        &self,
        engine: &Engine,
        source: &VfsPath,
        dest: &VfsPath,
    ) -> Option<CallToolResult> {
        self.refuse_transfer(engine, source, dest, Links::Listed, false)
            .await
    }

    /// [`WriteGuard::refuse_copy`] for a move, which also takes `source` away
    /// ([`WriteGuard::refuse_taking`]); the source's tree is read once for both.
    pub(crate) async fn refuse_move(
        &self,
        engine: &Engine,
        source: &VfsPath,
        dest: &VfsPath,
    ) -> Option<CallToolResult> {
        let links = match engine.copy_links().await {
            CopyLinks::Contents => Links::Moved,
            CopyLinks::Link | CopyLinks::Skip => Links::Kept,
        };
        self.refuse_transfer(engine, source, dest, links, true)
            .await
    }

    async fn refuse_transfer(
        &self,
        engine: &Engine,
        source: &VfsPath,
        dest: &VfsPath,
        links: Links,
        moving: bool,
    ) -> Option<CallToolResult> {
        if let Some(refusal) = self.refuse(dest).await {
            return Some(refusal);
        }
        if moving && let Some(refusal) = self.refuse_renaming(source).await {
            return Some(refusal);
        }
        let walk = Walk::new(self, dest, links).await;
        let tree = match source_tree(engine, source, &walk).await {
            Ok(tree) => tree,
            Err(answer) => return Some(answer),
        };
        for rels in [&tree.own, &tree.behind] {
            if let Some(refusal) = self.refuse_below(dest, rels).await {
                return Some(refusal);
            }
        }
        if let Some(refusal) = self.refuse_kept(source, dest, &tree.kept).await {
            return Some(refusal);
        }
        // What stays where it is gets no new name.
        if source != dest
            && let Some(refusal) = refusal_git_file(dest, &tree.git_files)
        {
            return Some(refusal);
        }
        if let Some(rel) = &tree.unjudged {
            return Some(refusal_unjudged(source, rel));
        }
        // What lies behind a link stays where it is.
        if moving && is_local(source) {
            return self.refuse_taking_below(source, &tree.own).await;
        }
        None
    }

    /// The refusal of a move or rename that takes the entry `at` away from where it is
    /// (RC-110-19): an entry in a protected place - the program moved aside, a file of the data
    /// folder, an autostart entry, a shell's start-up file - and a folder that holds one: the
    /// program's or the data folder anywhere below it, or, for a local folder, an entry below it
    /// that is protected by its name. Judged as written, as it really is and as Windows opens
    /// it, like a target. Copying and reading from there are not this guard's.
    pub(crate) async fn refuse_taking(&self, at: &VfsPath) -> Option<CallToolResult> {
        if let Some(refusal) = self.refuse_renaming(at).await {
            return Some(refusal);
        }
        if !is_local(at) {
            return None;
        }
        let rels = local_tree(&at.path).await;
        self.refuse_taking_below(at, &rels).await
    }

    /// [`WriteGuard::refuse_taking`] by the name of `at` alone: in a protected place, or a
    /// folder above the program's or the data folder. All a rename is judged by: what lies
    /// below a renamed folder stays in it, so its tree is not read - a folder with a Git
    /// repository in it is renamed like any other. What the new name makes of the entries is
    /// [`WriteGuard::refuse_renamed`]'s.
    pub(crate) async fn refuse_renaming(&self, at: &VfsPath) -> Option<CallToolResult> {
        if let Some(reason) = self.refuses(at).await {
            return Some(refusal_taken(at, reason, false));
        }
        let real = real_path(at).await;
        std::iter::once(&at.path)
            .chain(real.as_ref())
            .find_map(|path| judge_holding(path, &self.data_dirs, &self.program_dirs))
            .map(|reason| refusal_taken(at, reason, true))
    }

    /// [`WriteGuard::refuse_taking`] for the entries `rels` below the local folder `at`: the
    /// first that is protected where it is now.
    async fn refuse_taking_below(&self, at: &VfsPath, rels: &[PathBuf]) -> Option<CallToolResult> {
        let real = real_path(at).await;
        for rel in rels {
            for base in std::iter::once(&at.path).chain(real.as_ref()) {
                if let Some(reason) = self.judge(&base.join(rel)) {
                    return Some(refusal_taken(at, reason, true));
                }
            }
        }
        None
    }

    /// [`WriteGuard::refuse`] for every place unpacking `archive` (named relative to `panel`)
    /// into `dest` writes to: the archive's own folder (`own_folder`, judged under every name it
    /// can get) and each entry below it, with or without its folders. An archive that cannot
    /// be listed is answered with the engine's error: unpacking it would fail the same way.
    pub(crate) async fn refuse_unpack(
        &self,
        engine: &Engine,
        panel: Option<PanelId>,
        archive: &str,
        unpack: Unpack<'_>,
    ) -> Option<CallToolResult> {
        let tree = match archive_tree(engine, panel, Archive::File(archive)).await {
            Ok(tree) => tree,
            Err(answer) => return Some(answer),
        };
        let [rels, git_files] = [tree.own, tree.git_files].map(|rels| {
            if unpack.keep_paths {
                return rels;
            }
            rels.iter()
                .filter_map(|rel| rel.file_name().map(PathBuf::from))
                .collect::<Vec<_>>()
        });
        let roots = if unpack.own_folder {
            let name = Path::new(archive)
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            folder_names(&name)
                .into_iter()
                .map(|folder| unpack.dest.join(folder))
                .collect()
        } else {
            vec![unpack.dest.clone()]
        };
        for root in &roots {
            if let Some(refusal) = self.refuse(root).await {
                return Some(refusal);
            }
            if let Some(refusal) = self.refuse_below(root, &rels).await {
                return Some(refusal);
            }
            if let Some(refusal) = refusal_git_file(root, &git_files) {
                return Some(refusal);
            }
        }
        None
    }

    /// The refusal for the first of `rels` below `root` that is protected: judged as written,
    /// below `root` as it really is, and in its own folder as that really is - a folder already
    /// there can be a link into a protected place (RC-120-89, [`RealFolders`]).
    async fn refuse_below(&self, root: &VfsPath, rels: &[PathBuf]) -> Option<CallToolResult> {
        let real = real_path(root).await;
        let mut folders = real.clone().map(RealFolders::new);
        for rel in rels {
            for base in std::iter::once(&root.path).chain(real.as_ref()) {
                if let Some(reason) = self.judge(&base.join(rel)) {
                    return Some(refusal(&root.join(rel), reason));
                }
            }
            if let (Some(folders), Some(real)) = (folders.as_mut(), real.as_ref())
                && let (Some(dir), Some(name)) = (rel.parent(), rel.file_name())
            {
                let folder = folders.of(dir).await;
                if folder != real.join(dir)
                    && let Some(reason) = self.judge(&folder.join(name))
                {
                    return Some(refusal(&root.join(rel), reason));
                }
            }
        }
        None
    }
}

/// The guard as a job asks it before each entry it writes (`rc_ops`' write guard, RC-120-40): the
/// place as written and, on the local backend, as it really is by then.
pub(crate) fn job_judge(db: &Db, program_dirs: &[PathBuf]) -> rc_engine::WriteJudge {
    let guard = WriteGuard::new(db, program_dirs);
    std::sync::Arc::new(move |path, local, what| {
        let judge = |path: &Path| match what {
            Written::File => guard.judge_file(path),
            Written::Folder => guard.judge(path),
            Written::Link => guard.leads(path),
        };
        let real = || match what {
            Written::Link => Some(real_now(path.parent()?)?.join(path.file_name()?)),
            _ => real_now(path),
        };
        judge(path).or_else(|| judge(&local.then(real).flatten()?))
    })
}

/// Gives `engine` the guards the jobs of MCP calls run under; the first ones attached stay. The
/// app attaches them at every start, with the MCP server switched off too: a restored transfer
/// or a saved list may hold such a job (RC-130-21).
pub fn attach_guards(engine: &Engine, db: &Db) {
    let program_dirs = program_dirs();
    let _ = engine.attach_read_judge(crate::guard::sensitive_path);
    let _ = engine.attach_write_judge(job_judge(db, &program_dirs));
    let _ = engine.attach_rename_guard(job_renames(db, &program_dirs));
}

/// Where and how `archives_extract` unpacks.
#[derive(Clone, Copy)]
pub(crate) struct Unpack<'a> {
    pub(crate) dest: &'a VfsPath,
    pub(crate) own_folder: bool,
    pub(crate) keep_paths: bool,
}

/// Every name an archive's own folder can get: its file name with any number of endings cut
/// (`site.tar.gz`, `site.tar`, `site`) - more than the unpacker cuts, never fewer.
fn folder_names(file: &str) -> Vec<String> {
    let mut names = vec![file.to_owned()];
    let mut name = file;
    while let Some((stem, _)) = name.rsplit_once('.') {
        if stem.is_empty() {
            break;
        }
        names.push(stem.to_owned());
        name = stem;
    }
    names
}

impl RcMcpServer {
    /// The write guard of a call.
    pub(crate) fn write_guard(&self) -> WriteGuard {
        WriteGuard::new(&self.context.db, &self.context.program_dirs)
    }
}

#[cfg(test)]
#[path = "guard_write_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "guard_write_program_tests.rs"]
mod program_tests;

#[cfg(test)]
#[path = "guard_write_source_tests.rs"]
mod source_tests;

#[cfg(test)]
#[path = "guard_write_trees_tests.rs"]
mod trees_tests;

#[cfg(all(test, unix))]
#[path = "guard_write_links_tests.rs"]
mod links_tests;

#[cfg(test)]
#[path = "guard_write_places_tests.rs"]
mod places_tests;

#[cfg(test)]
#[path = "guard_write_job_tests.rs"]
mod job_tests;

#[cfg(test)]
#[path = "guard_write_combine_tests.rs"]
mod combine_tests;

#[cfg(test)]
#[path = "plugin_tree_tests.rs"]
mod plugin_tree_tests;

#[cfg(test)]
#[path = "plugin_connection_tests.rs"]
mod plugin_connection_tests;
