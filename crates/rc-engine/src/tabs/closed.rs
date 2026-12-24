//! The tabs a person closed, for `tabs.reopen` (Ctrl+Shift+T, RC-130-74).
//!
//! Each panel remembers its last [`REOPEN_LIMIT`] closed tabs, those of `tabs.close_all` too, with
//! all that a tab keeps while another one is shown. They are memory of this run alone: nothing is
//! stored. A tab's terminal sessions ended when it closed, so it comes back on its files.
//!
//! A tab being opened again is out of the memory while its folder is read, so two calls at once
//! open two tabs; when that fails, or nobody waits for it any more, it returns to its place there
//! ([`Taken`]).

use rc_vfs::{BackendId, VfsPath};

use super::{Tab, TabId, Tabs, TabsError, shown::show_tab};
use crate::{
    ConnectionId, Engine, EngineError, ListMode, Outcome, PanelId, PanelView,
    remote::asleep::ground,
};

/// How many closed tabs a panel remembers; one more drops the oldest.
pub(crate) const REOPEN_LIMIT: usize = 20;

/// A closed tab.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ClosedTab {
    /// Its number among all closed tabs of the run: the highest closed last.
    order: u64,
    /// Its place in the row when it closed.
    index: usize,
    tab: Tab,
}

/// The closed tabs of both panels.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct ClosedTabs {
    /// Per panel, the last closed one at the end.
    rows: [Vec<ClosedTab>; 2],
    next: u64,
    /// Whether the panels' rows have changed sides an odd number of times.
    swapped: bool,
}

impl ClosedTabs {
    /// Puts `closed` where its number belongs; the oldest goes when the panel has too many.
    fn put(&mut self, panel: PanelId, closed: ClosedTab) {
        let row = &mut self.rows[panel.index()];
        let at = row.partition_point(|other| other.order < closed.order);
        row.insert(at, closed);
        if row.len() > REOPEN_LIMIT {
            row.remove(0);
        }
    }

    /// The panels exchanged their rows: the closed tabs go along.
    pub(super) fn swap(&mut self) {
        self.rows.swap(0, 1);
        self.swapped = !self.swapped;
    }

    /// The remembered tabs of `panel`.
    pub(super) fn tabs_mut(&mut self, panel: PanelId) -> impl Iterator<Item = &mut Tab> {
        self.rows[panel.index()]
            .iter_mut()
            .map(|closed| &mut closed.tab)
    }
}

impl Tabs {
    /// Closes the tab at `index` unless it is the last one, and remembers it; whether it closed.
    pub fn close(&mut self, panel: PanelId, index: usize) -> bool {
        let Some(mut tab) = self.remove(panel, index) else {
            return false;
        };
        tab.shown = None;
        if tab.view == PanelView::Terminal {
            tab.view = PanelView::Files;
        }
        let order = self.closed.next;
        self.closed.next += 1;
        self.closed.put(panel, ClosedTab { order, index, tab });
        true
    }

    /// Whether `panel` remembers a closed tab.
    #[must_use]
    pub fn has_closed(&self, panel: PanelId) -> bool {
        !self.closed.rows[panel.index()].is_empty()
    }

    /// A deleted column set's tabs show the full view, the remembered ones too.
    pub fn forget_mode(&mut self, panel: PanelId, gone: ListMode) {
        let open = self.sets[panel.index()].tabs_mut().iter_mut();
        for tab in open.chain(self.closed.tabs_mut(panel)) {
            if tab.mode == gone {
                tab.mode = ListMode::Full;
            }
        }
    }
}

/// The last closed tab of a panel, taken out of the memory to be opened. Dropped before
/// [`Taken::keep`], it goes back; never drop it while the state is locked.
struct Taken<'a> {
    engine: &'a Engine,
    panel: PanelId,
    /// [`ClosedTabs::swapped`] when it was taken: which side its row was on.
    swapped: bool,
    closed: Option<ClosedTab>,
}

impl Taken<'_> {
    /// It does not go back.
    fn keep(mut self) -> Option<ClosedTab> {
        self.closed.take()
    }
}

/// The panel that has the row now which `panel` had when it was `swapped`.
fn side(tabs: &Tabs, panel: PanelId, swapped: bool) -> PanelId {
    if tabs.closed.swapped == swapped {
        panel
    } else {
        panel.other()
    }
}

impl Drop for Taken<'_> {
    fn drop(&mut self) {
        if let Some(closed) = self.closed.take() {
            let mut state = self.engine.state();
            let panel = side(&state.tabs, self.panel, self.swapped);
            state.tabs.closed.put(panel, closed);
        }
    }
}

impl Engine {
    /// Whether `tabs.reopen` has a tab to open in `panel`: what the window's menus grey the entry
    /// by.
    #[must_use]
    pub fn can_reopen_tab(&self, panel: PanelId) -> bool {
        self.state().tabs.has_closed(panel)
    }

    fn take_closed(&self, panel: PanelId) -> Option<Taken<'_>> {
        let mut state = self.state();
        let closed = state.tabs.closed.rows[panel.index()].pop()?;
        Some(Taken {
            engine: self,
            panel,
            swapped: state.tabs.closed.swapped,
            closed: Some(closed),
        })
    }

    /// `tabs.reopen`: the panel's last closed tab stands at its place again and is shown, in its
    /// folder or, when that is gone, the nearest folder above it, with its history, order, view,
    /// name, lock, file filter and cursor. A tab of a server connects, as `tabs.select` does; when
    /// it cannot be shown it stays remembered. A tab whose connection was deleted is passed, as at
    /// the start of the program.
    ///
    /// An MCP call opens no tab on a network share: `tabs.open` would refuse it that folder
    /// (RC-080-10), and here no argument names it for the server to judge.
    pub(crate) async fn reopen_tab(&self, panel: Option<PanelId>) -> Result<Outcome, EngineError> {
        let panel = self.resolve(panel);
        loop {
            let taken = self.take_closed(panel).ok_or(TabsError::NoClosedTab)?;
            let Some((path, sort)) = taken
                .closed
                .as_ref()
                .map(|closed| (closed.tab.path.clone(), closed.tab.sort))
            else {
                continue;
            };
            let place = ground(&path);
            if self.connection_deleted(&place.backend).await {
                taken.keep();
                continue;
            }
            if crate::read_guard::from_mcp() && on_a_share(place) {
                return Err(TabsError::ClosedTabOnNetwork.into());
            }
            let show_hidden = self.state().show_hidden;
            let connects = place.backend.connection_id().is_some();
            let listing = self.list_tab(&path, sort, show_hidden, connects).await?;
            let swapped = taken.swapped;
            let Some(closed) = taken.keep() else {
                continue;
            };
            let (id, turned) = {
                let mut guard = self.state();
                let state = &mut *guard;
                let id = side(&state.tabs, panel, swapped);
                let tab = state.tabs.insert_again(id, closed.index, closed.tab);
                (id, show_tab(state, id, tab, show_hidden, Some(listing))?)
            };
            self.tab_shown(id, turned);
            self.columns_follow(id, false).await;
            return Ok(self.tabs_outcome(id));
        }
    }

    /// Whether `backend` is on a connection that was deleted; an open quick connection, which
    /// nothing stores, is there.
    async fn connection_deleted(&self, backend: &BackendId) -> bool {
        let quick = backend
            .connection_id()
            .is_some_and(|id| self.is_quick(ConnectionId(id)));
        !quick && self.names_connection(backend).await == Some(false)
    }
}

/// Whether `place` is on a network share by its path.
fn on_a_share(place: &VfsPath) -> bool {
    place.backend == BackendId::Local
        && crate::network_path(&place.path.to_string_lossy()).is_some()
}

impl Tabs {
    /// Puts `tab` back at place `index` (the last one when the row is shorter) under a new id; the
    /// active tab stays active.
    fn insert_again(&mut self, panel: PanelId, index: usize, tab: Tab) -> TabId {
        let id = self.next_tab_id();
        self.set_mut(panel).insert(index, Tab { id, ..tab });
        id
    }
}

#[cfg(test)]
#[path = "closed_tests.rs"]
mod tests;
