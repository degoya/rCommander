//! A change kept over a restart (owner, 2026-11-07): quitting never waits and never uploads.
//! The copies whose change is not on the server stay with their session files, the others go
//! ([`Engine::finish_remote_edits`]). The next start takes each kept one up again
//! ([`Engine::restore_remote_edits`]) and asks Upload - checked against its baseline like any
//! upload - Discard or Later; a copy that turns out unchanged goes without a word.

use std::{
    fs,
    path::{Path, PathBuf},
};

use super::{
    Edit, RemoteEditChange, RemoteEditQuestion, RemoteEditState, Stamp, folder, rules, watch::Watch,
};
use crate::recover::LogPanic as _;
use crate::{Engine, check_name, unpacked};

/// A kept copy found at the start: its folder (now this process's), its session, its stamp.
type Found = (PathBuf, folder::Session, Option<Stamp>);

/// What a start found of the last run's server copies.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KeptEdits {
    /// The copies with a change, each asked about now.
    pub offered: usize,
    /// The folder of the copies that cannot be offered, while there is one.
    pub aside: Option<PathBuf>,
}

impl Engine {
    /// Takes up the copies an ended run kept with a change, each with the question Upload,
    /// Discard or Later. An unchanged copy is removed; one whose session does not read is set
    /// aside ([`folder::set_aside`]); one more than can be edited at once stays for a later start.
    pub async fn restore_remote_edits(&self) -> KeptEdits {
        let Some(root) = self.edit_root() else {
            return KeptEdits::default();
        };
        let mut roots = vec![root.clone()];
        if self.edits().root.is_none() {
            // Where the copies lay up to 0.43.
            roots.extend(unpacked::root());
        }
        let found = tokio::task::spawn_blocking(move || {
            let own = std::process::id();
            roots
                .iter()
                .flat_map(|root| take_kept(root, own))
                .collect::<Vec<_>>()
        })
        .await
        .log_panic("remote_edit.restore")
        .unwrap_or_default();
        let mut offered = 0;
        for (dir, session, stamp) in found {
            let edit = Edit {
                file: dir.join(&session.name),
                dir,
                shown: session.shown,
                remote: session.remote,
                server: session.server,
                name: session.name,
                baseline: session.baseline,
                in_step: session.synced,
                watch: Watch::new(stamp),
                in_place: session.in_place,
                state: RemoteEditState::Changed,
                question: Some(RemoteEditQuestion::Kept),
                uploading: false,
                again: false,
                closed: tokio_util::sync::CancellationToken::new(),
            };
            match self.adopt_edit(edit).await {
                Ok(id) => {
                    self.announce_edit(id, RemoteEditChange::Asked);
                    offered += 1;
                }
                // Its folder and session stay, this process's: the next start finds them.
                Err(error) => {
                    tracing::warn!(
                        code = error.code(),
                        "a kept server copy waits for a later start"
                    );
                }
            }
        }
        let aside = tokio::task::spawn_blocking(move || folder::aside(&root))
            .await
            .log_panic("remote_edit.aside")
            .unwrap_or_default();
        KeptEdits { offered, aside }
    }

    /// At quit: the copies with a change the server does not have stay with their session
    /// files for the next start - set aside when the session cannot be written -, the others go;
    /// how many stay. Nothing is uploaded and nothing waited for. Blocking, a few small files:
    /// the window calls it on its way out.
    pub fn finish_remote_edits(&self) -> usize {
        let edits = std::mem::take(&mut self.edits().edits);
        let mut kept = 0;
        for edit in edits.into_values() {
            let changed = edit.state.unsaved()
                || edit.question == Some(RemoteEditQuestion::Kept)
                || rules::local_stamp(&edit.file) != edit.in_step;
            let stays = changed
                && (folder::write_session(&edit.dir, &edit.session()).is_ok()
                    // The session of the opening still tells the next start whose copy it is.
                    || folder::session_path(&edit.dir).is_file()
                    || folder::set_aside(&edit.dir).is_some());
            if stays {
                kept += 1;
            } else {
                folder::remove(&edit.dir);
            }
        }
        kept
    }
}

/// The kept copies under `root` of ended processes other than `own`, each moved into a folder
/// named after `own` - of two starts at once only one takes it. A folder without a session file
/// was never edited; with one that does not read, or names no copy, nobody knows whether its
/// copy holds a change: it is set aside. Blocking.
fn take_kept(root: &Path, own: u32) -> Vec<Found> {
    let mut found = Vec::new();
    for dir in folder::folders(root, |pid| pid != own && !unpacked::alive(pid)) {
        if !folder::session_path(&dir).exists() {
            folder::remove(&dir);
            continue;
        }
        let session = folder::read_session(&dir).filter(|session| {
            check_name(&session.name).is_ok()
                && session.remote.backend.is_server()
                && session.shown.backend == session.remote.backend
        });
        let copy = session.map(|session| {
            let stamp = rules::local_stamp(&dir.join(&session.name));
            (session, stamp)
        });
        match copy {
            Some((session, stamp)) if stamp.is_some() => {
                if stamp == session.synced {
                    folder::remove(&dir);
                } else if let Some(moved) = take_over(&dir, own) {
                    found.push((moved, session, stamp));
                }
            }
            _ => {
                let _ = folder::set_aside(&dir);
            }
        }
    }
    found
}

/// Renames the folder `dir` (`edit-<pid>-<random>`) and its session file to `own`'s name; the
/// new folder, or `None` when another start took it first.
fn take_over(dir: &Path, own: u32) -> Option<PathBuf> {
    let name = dir.file_name()?.to_str()?;
    let random = name.strip_prefix(folder::PREFIX)?.split_once('-')?.1;
    let moved = dir.with_file_name(format!("{}{own}-{random}", folder::PREFIX));
    fs::rename(dir, &moved).ok()?;
    if fs::rename(folder::session_path(dir), folder::session_path(&moved)).is_err() {
        // The session stayed behind: put the folder back for a later start.
        let _ = fs::rename(&moved, dir);
        return None;
    }
    Some(moved)
}

#[cfg(test)]
#[path = "kept_tests.rs"]
mod tests;
