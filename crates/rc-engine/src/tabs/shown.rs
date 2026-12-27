//! A panel shows another of its tabs: `tabs.select`, the neighbour of a tab that closes, and what is
//! listed for either.
//!
//! A tab that came back at the start on a connection is not connected (RC-130-14,
//! `remote/asleep.rs`): selecting it connects, also when the panel shows it already. Where nobody
//! chose it - its neighbour closed - it is shown as it is.

use std::sync::Arc;

use rc_vfs::{Entry, VfsPath};

use super::{
    TabId, TabsError,
    commands::{split, tab_state},
};
use crate::{
    ArchiveInfo, Engine, EngineError, EngineEvent, Outcome, PanelId, SortOrder, State,
    commands::io_cancel::is_cancelled, remote::asleep::ground, state::list_sorted,
};

/// A folder read for a tab: where it is, its entries in the tab's order and, inside an archive, what
/// the archive says about them.
pub(super) type Listing = (VfsPath, Vec<Entry>, Option<Arc<ArchiveInfo>>);

impl Engine {
    /// `tabs.select`: the panel shows tab `tab`, in its folder or, when that is gone, the
    /// nearest folder above it that is still there - its files or its own terminal, as the tab
    /// was left (RC-120-04). A tab switch sends no shell anywhere: each stays where it is. A tab
    /// that came back at the start and was not opened yet is connected now, the shown one too
    /// (RC-130-14); when that fails it stays as it was. A tab on a drive that was unplugged shows
    /// the folder a shown panel would go to (RC-130-93, `commands/leave_drive.rs`); a locked one
    /// keeps its folder and is not shown.
    pub(crate) async fn select_tab(
        &self,
        panel: Option<PanelId>,
        tab: TabId,
    ) -> Result<Outcome, EngineError> {
        let id = self.resolve(panel);
        let (target, again, show_hidden) = {
            let mut state = self.state();
            state.sync_tab(id);
            let set = state.tabs.set(id);
            let index = set.index_of(tab).ok_or(TabsError::TabNotFound { tab })?;
            // The shown tab once more: only when it is not connected yet (RC-130-14).
            let again = index == set.active();
            let target = (!again || state.panel(id).unconnected).then(|| set.tabs()[index].clone());
            (target, again, state.show_hidden)
        };
        let Some(target) = target else {
            return Ok(self.tabs_outcome(id));
        };
        let left = self.tab_elsewhere(id, &target.path, &target.history).await;
        if let Some((drive, _)) = left.as_ref().filter(|_| target.locked) {
            return Err(EngineError::DriveNotReady {
                drive: drive.clone(),
            });
        }
        let (drive, path) = left.map_or((None, target.path), |(drive, to)| (Some(drive), to));
        let connects = path.backend.connection_id().is_some();
        let listing = self
            .list_tab(&path, target.sort, show_hidden, connects)
            .await?;
        if again && !self.shows_unconnected(id, tab) {
            // The panel went elsewhere while the connection came about.
            return Ok(self.tabs_outcome(id));
        }
        let turned = self.install_tab(id, tab, show_hidden, Some(listing))?;
        self.tab_shown(id, turned);
        self.columns_follow(id, false).await;
        if let Some(drive) = drive {
            self.publish(EngineEvent::DriveLeft { panel: id, drive });
        }
        Ok(self.tabs_outcome(id))
    }

    /// The folder `path` of a tab somebody chose, or the nearest one above it, opened and listed in
    /// `sort` order. With `connects` its backend is opened first in any case: a server's goes when
    /// it is idle, and its tab logs in again when shown.
    pub(super) async fn list_tab(
        &self,
        path: &VfsPath,
        sort: SortOrder,
        show_hidden: bool,
        connects: bool,
    ) -> Result<Listing, EngineError> {
        let place = ground(path);
        let slept = self.asleep(place);
        if slept || connects {
            self.open_waiting(place).await?;
        }
        let listed = self.list_nearest(path, sort, show_hidden).await;
        if listed.is_err() && slept {
            // It did not come about: nothing but the person tries again.
            self.put_to_sleep(place);
        }
        listed
    }

    /// Whether panel `id` shows tab `tab`, not connected yet.
    fn shows_unconnected(&self, id: PanelId, tab: TabId) -> bool {
        let state = self.state();
        state.panel(id).unconnected && state.tabs.set(id).active_tab().id == tab
    }

    /// [`show_tab`] under a lock of its own.
    fn install_tab(
        &self,
        id: PanelId,
        tab: TabId,
        show_hidden: bool,
        listing: Option<Listing>,
    ) -> Result<bool, EngineError> {
        show_tab(&mut self.state(), id, tab, show_hidden, listing)
    }

    /// The active tab of panel `id` closes and its neighbour `tab` is shown; one that is not
    /// connected yet stays so, for nobody chose it (RC-130-14). A locked one on a drive that was
    /// unplugged keeps its folder: the other folder opens in a tab beside it, so the closing goes
    /// through (RC-130-93).
    pub(super) async fn show_neighbour(&self, id: PanelId, tab: TabId) -> Result<(), EngineError> {
        let (next, show_hidden) = {
            let state = self.state();
            let set = state.tabs.set(id);
            let index = set.index_of(tab).ok_or(TabsError::TabNotFound { tab })?;
            (set.tabs()[index].clone(), state.show_hidden)
        };
        let path = next.path;
        if next.locked
            && let Some((drive, folder)) = self.tab_elsewhere(id, &path, &next.history).await
        {
            self.open_tab_at(id, folder).await?;
            self.publish(EngineEvent::DriveLeft { panel: id, drive });
            return Ok(());
        }
        if self.asleep(&path) {
            let turned = self.install_tab(id, tab, show_hidden, None)?;
            self.tab_shown(id, turned);
        } else {
            self.select_tab(Some(id), tab).await?;
        }
        Ok(())
    }

    /// `path` listed in `sort` order, or else the nearest folder above it that lists: the folder
    /// listed, its entries and, inside an archive, what the archive says about them. Each step
    /// asks its own backend: above an archive's root is the folder of the archive file. The
    /// first failure is the error when nothing above lists either; a stopped wait (`cancelled`) is
    /// the answer at once.
    pub(crate) async fn list_nearest(
        &self,
        path: &VfsPath,
        sort: SortOrder,
        show_hidden: bool,
    ) -> Result<Listing, EngineError> {
        self.tree_ready(path).await;
        let mut first = None;
        let mut candidate = Some(path.clone());
        while let Some(folder) = candidate {
            let listed = match self.vfs(&folder) {
                Ok(vfs) => {
                    let vfs = self.attended(vfs);
                    self.panel_wait(&folder, list_sorted(&vfs, &folder, sort, show_hidden))
                        .await
                }
                Err(error) => Err(error),
            };
            match listed {
                Ok(entries) => {
                    let archive = self.archive_info(&folder).await;
                    return Ok((folder, entries, archive));
                }
                // Stopped by the person: the folders above would only wait again (RC-130-39).
                Err(error) if is_cancelled(&error) => return Err(error),
                Err(error) => {
                    if first.is_none() {
                        first = Some(error);
                    }
                    candidate = folder.parent();
                }
            }
        }
        Err(first.unwrap_or(EngineError::BackendUnavailable))
    }
}

/// Panel `id` shows its tab `tab` with what `listing` read; `None` leaves the folder unread and the
/// panel unconnected (RC-130-14). Whether the panel shows another view or terminal session than
/// before.
pub(super) fn show_tab(
    state: &mut State,
    id: PanelId,
    tab: TabId,
    show_hidden: bool,
    listing: Option<Listing>,
) -> Result<bool, EngineError> {
    let index = state
        .tabs
        .set(id)
        .index_of(tab)
        .ok_or(TabsError::TabNotFound { tab })?;
    state.sync_tab(id);
    state.end_counts(id);
    let before = state.looks(id);
    let (panel, tabs) = split(state, id);
    tabs.activate(id, index);
    let stored = tabs.set(id).active_tab().path.clone();
    let unconnected = listing.is_none();
    let (path, entries, archive) = listing.unwrap_or_else(|| (stored.clone(), Vec::new(), None));
    if path != stored {
        tabs.visited(id, &path);
    }
    let shown = tabs.set_mut(id).active_tab_mut();
    shown.path.clone_from(&path);
    let order = (shown.sort, shown.mode);
    let cursor = shown.cursor.take();
    let files = shown.file_filter.clone();
    let (view, terminal) = (shown.view, shown.shown);
    *panel = tab_state(
        panel,
        path,
        entries,
        order,
        view,
        show_hidden,
        cursor.as_deref(),
    );
    panel.set_file_filter(files);
    panel.archive = archive;
    panel.unconnected = unconnected;
    state.shown[id.index()] = terminal;
    Ok(state.looks(id) != before)
}

#[cfg(test)]
#[path = "shown_tests.rs"]
mod tests;
