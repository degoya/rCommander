//! `panel.leave_drive`: a panel leaves a drive that was unplugged (RC-130-93, #61).
//!
//! Whether a drive is gone is the drive catalog's to say (`drives/catalog/gone.rs`): missing in the
//! system's lists and its root not there. Then the panel goes to the folder it showed last on a
//! local drive that is there - the shown tab's history first, the panel's last folder per drive
//! after it - else to the home folder, and [`EngineEvent::DriveLeft`] names the drive.
//!
//! - The window asks ([`Engine::lost_panels`], beside its queue) after each list of the drive bar and
//!   sends the command through its queue once nothing in the window rests on the old folder
//!   (`app/drive_bar/gone.rs`). A headless engine moves no panel.
//! - An archive on the drive and a flat view whose folder lies there leave with it. A panel that
//!   shows its terminal stays until it shows its files: the shell would be sent along with a typed
//!   `cd` (RC-040-04).
//! - A tab nobody looks at stays; selecting it asks the same question ([`Engine::tab_elsewhere`]). A
//!   locked tab keeps its folder: the shown one opens the other folder beside itself, a selected one
//!   answers `drive_not_ready`.
//! - Jobs hold their own paths, so none of them is redirected.
//! - The drive back in its place brings no panel back: its button shows the folder the panel had
//!   there, as for any drive.

use std::collections::BTreeMap;

use rc_vfs::{BackendId, VfsError, VfsPath};

use super::io_cancel::is_cancelled;
use crate::{
    Engine, EngineError, EngineEvent, Outcome, PanelId, PanelView, drives::drive_key,
    tabs::history::History,
};

/// The folder a panel showed last on each drive, by the drive's id.
#[derive(Debug, Default)]
pub(crate) struct LastDirs {
    dirs: BTreeMap<String, VfsPath>,
    /// The drives, the one shown last at the end.
    order: Vec<String>,
}

impl LastDirs {
    pub(crate) fn insert(&mut self, drive: String, path: VfsPath) {
        self.order.retain(|known| *known != drive);
        self.order.push(drive.clone());
        self.dirs.insert(drive, path);
    }

    pub(crate) fn get(&self, drive: &str) -> Option<&VfsPath> {
        self.dirs.get(drive)
    }

    /// The folders, the one shown last first.
    fn latest_first(&self) -> impl Iterator<Item = &VfsPath> {
        self.order
            .iter()
            .rev()
            .filter_map(|drive| self.dirs.get(drive))
    }
}

impl Engine {
    /// Whether a panel that shows files stands on a drive the last list did not have: only then is
    /// [`Engine::lost_panels`] worth asking. Reads no drive.
    #[must_use]
    pub fn misses_drive(&self) -> bool {
        let missing = self.inner.drives.missing_roots();
        !missing.is_empty()
            && PanelId::BOTH.into_iter().any(|id| {
                self.files_at(id)
                    .and_then(|path| self.key_of(&path))
                    .is_some_and(|key| missing.iter().any(|(id, _)| *id == key))
            })
    }

    /// The panels whose drive is gone and that have somewhere to go. It may wait for a sleeping
    /// disk, so the window asks it beside its queue; the command then finds the way open.
    pub async fn lost_panels(&self) -> Vec<PanelId> {
        let mut lost = Vec::new();
        for id in PanelId::BOTH {
            let Some(path) = self.files_at(id) else {
                continue;
            };
            if self.lost_drive(&path).await.is_none() {
                continue;
            }
            let history = self.shown_history(id);
            if self.way_off(id, &history, &[]).await.is_some() {
                lost.push(id);
            }
        }
        lost
    }

    /// `panel.leave_drive`: the panel, on a drive that is gone, shows the folder it goes to; any
    /// other panel stays.
    pub(crate) async fn leave_drive(&self, panel: Option<PanelId>) -> Result<Outcome, EngineError> {
        let id = self.resolve(panel);
        if let Some(path) = self.files_at(id)
            && let Some(drive) = self.lost_drive(&path).await
        {
            let history = self.shown_history(id);
            let mut refused = Vec::new();
            while let Some(folder) = self.way_off(id, &history, &refused).await {
                // It went elsewhere by itself meanwhile (an agent's navigate).
                if self.files_at(id).as_ref() != Some(&path) {
                    break;
                }
                match self.show_path(id, folder.clone()).await {
                    Ok(_) => {
                        self.publish(EngineEvent::DriveLeft { panel: id, drive });
                        break;
                    }
                    Err(error) if is_cancelled(&error) => return Err(error),
                    Err(error) => {
                        tracing::debug!(code = error.code(), "a folder to go to does not list");
                        refused.push(folder);
                    }
                }
            }
        }
        Ok(Outcome::Panel(self.snapshot(Some(id))))
    }

    /// Where a tab of panel `id` that shows `path` goes when it is selected and its drive is gone:
    /// the drive's label and the folder. `None` when it can be shown as it is.
    pub(crate) async fn tab_elsewhere(
        &self,
        id: PanelId,
        path: &VfsPath,
        history: &History,
    ) -> Option<(String, VfsPath)> {
        let drive = self.lost_drive(path).await?;
        let folder = self.way_off(id, history, &[]).await?;
        Some((drive, folder))
    }

    /// Whether the drive `path` lies on is there, as far as its root says; one the lists never had
    /// is.
    pub(crate) async fn drive_stands(&self, path: &VfsPath) -> bool {
        match self.key_of(path) {
            Some(key) => self.inner.drives.stands(&key).await != Some(false),
            None => true,
        }
    }

    /// The label of the drive `path` lies on, when that drive is gone.
    async fn lost_drive(&self, path: &VfsPath) -> Option<String> {
        self.inner.drives.gone(&self.key_of(path)?).await
    }

    /// The drive of `path`, a missing one told from the drive its empty mount point lies on.
    fn key_of(&self, path: &VfsPath) -> Option<String> {
        let mut roots = self.inner.drives.roots();
        roots.extend(self.inner.drives.missing_roots());
        drive_key(path, &roots)
    }

    /// The folder of panel `id`, unless it shows its terminal.
    fn files_at(&self, id: PanelId) -> Option<VfsPath> {
        let state = self.state();
        let panel = state.panel(id);
        (panel.view != PanelView::Terminal).then(|| panel.path.clone())
    }

    fn shown_history(&self, id: PanelId) -> History {
        self.state().tabs.set(id).active_tab().history.clone()
    }

    /// The first folder to go to that is there and not in `refused`: `history` from the shown folder
    /// back, then what lies ahead, the panel's last folder on each drive, the home folder. Only
    /// folders of local drives the last list had; a drive that does not answer is asked once.
    async fn way_off(
        &self,
        id: PanelId,
        history: &History,
        refused: &[VfsPath],
    ) -> Option<VfsPath> {
        let (behind, ahead) = history.entries().split_at(history.pos());
        let mut folders: Vec<VfsPath> = behind.iter().rev().chain(ahead).cloned().collect();
        folders.extend(self.state().last_dirs[id.index()].latest_first().cloned());
        let mut silent: Vec<String> = Vec::new();
        for folder in folders {
            if folder.backend != BackendId::Local || refused.contains(&folder) {
                continue;
            }
            let Some(key) = self.key_of(&folder) else {
                continue;
            };
            if !self.inner.drives.has_local(&key) || silent.contains(&key) {
                continue;
            }
            match self.inner.local.stat(&folder.path).await {
                Ok(entry) if entry.is_dir_like() => return Some(folder),
                Ok(_) | Err(VfsError::NotFound { .. }) => {}
                Err(_) => silent.push(key),
            }
        }
        let home = directories::BaseDirs::new().map(|dirs| VfsPath::local(dirs.home_dir()))?;
        let there = self.inner.local.stat(&home.path).await;
        (!refused.contains(&home) && there.is_ok_and(|entry| entry.is_dir_like())).then_some(home)
    }
}

#[cfg(test)]
#[path = "leave_drive_tests.rs"]
mod tests;
