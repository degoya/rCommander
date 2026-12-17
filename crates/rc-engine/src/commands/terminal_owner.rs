//! Which folder tab a terminal session belongs to (RC-120-04): each tab has its own sessions and
//! shows its own files or terminal, so a click on another tab shows that tab's content. A
//! session belongs to the tab that was active in its panel when it started; the panel is found
//! through the tab, so a tab row that changes panels (Ctrl+Shift+U) takes its sessions along.
//! Closing a tab ends its sessions; a tab row replaced by a workspace or an import hands them
//! to the panel's active tab.

use std::collections::BTreeMap;

use rc_term::TermId;

use crate::{Engine, PanelId, PanelView, State, TabId};

/// A tab that owns sessions, as the state said at one moment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Owner {
    pub(crate) panel: PanelId,
    /// Whether the panel shows the tab.
    pub(crate) active: bool,
    /// The session the tab shows in its terminal view: the panel's own for the active tab.
    pub(crate) shown: Option<TermId>,
}

/// The view and the shown session of one tab, to change: the panel's own for the active tab,
/// the tab's kept ones for another.
pub(crate) struct TabLook<'a> {
    pub(crate) panel: PanelId,
    pub(crate) active: bool,
    pub(crate) view: &'a mut PanelView,
    pub(crate) shown: &'a mut Option<TermId>,
}

impl State {
    /// The id of the tab panel `panel` shows.
    pub(crate) fn active_tab(&self, panel: PanelId) -> TabId {
        self.tabs.set(panel).active_tab().id
    }

    /// The owner `tab` is now; `None` for a tab that is gone.
    pub(crate) fn owner(&self, tab: TabId) -> Option<Owner> {
        let panel = self.tabs.panel_of(tab)?;
        let set = self.tabs.set(panel);
        let index = set.index_of(tab)?;
        let active = index == set.active();
        let shown = if active {
            self.shown[panel.index()]
        } else {
            set.tabs()[index].shown
        };
        Some(Owner {
            panel,
            active,
            shown,
        })
    }

    /// The session `tab` shows in its terminal view now; `None` while it shows its files.
    pub(crate) fn shown_shell(&self, tab: TabId) -> Option<TermId> {
        let owner = self.owner(tab)?;
        let view = if owner.active {
            self.panel(owner.panel).view
        } else {
            let set = self.tabs.set(owner.panel);
            set.tabs()[set.index_of(tab)?].view
        };
        owner.shown.filter(|_| view == PanelView::Terminal)
    }

    /// Every tab of both panels as an owner.
    pub(crate) fn owners(&self) -> BTreeMap<TabId, Owner> {
        PanelId::BOTH
            .into_iter()
            .flat_map(|panel| self.tabs.set(panel).tabs().iter().map(|tab| tab.id))
            .filter_map(|tab| Some((tab, self.owner(tab)?)))
            .collect()
    }

    /// What tab `tab` shows, to change; `None` for a tab that is gone.
    pub(crate) fn tab_look(&mut self, tab: TabId) -> Option<TabLook<'_>> {
        let panel = self.tabs.panel_of(tab)?;
        let State {
            left,
            right,
            shown,
            tabs,
            ..
        } = self;
        let set = tabs.set_mut(panel);
        let index = set.index_of(tab)?;
        if index == set.active() {
            let live = match panel {
                PanelId::Left => left,
                PanelId::Right => right,
            };
            return Some(TabLook {
                panel,
                active: true,
                view: &mut live.view,
                shown: &mut shown[panel.index()],
            });
        }
        let kept = &mut set.tabs_mut()[index];
        Some(TabLook {
            panel,
            active: false,
            view: &mut kept.view,
            shown: &mut kept.shown,
        })
    }
}

impl Engine {
    /// The id of the tab `panel` shows: the one a new session there belongs to.
    pub(super) fn active_tab_of(&self, panel: PanelId) -> TabId {
        self.state().active_tab(panel)
    }

    /// The sessions of the tabs `tabs`, oldest first.
    fn sessions_of(&self, tabs: &[TabId]) -> Vec<TermId> {
        self.terminals()
            .iter()
            .filter(|(_, entry)| tabs.contains(&entry.tab))
            .map(|(terminal, _)| *terminal)
            .collect()
    }

    /// Ends the sessions of the tabs `tabs`, which are about to close: each through
    /// `terminal.close`, without a question (owner, 2026-12-06).
    pub(crate) async fn end_tab_sessions(&self, tabs: &[TabId]) {
        for terminal in self.sessions_of(tabs) {
            if let Err(error) = self.close_terminal(terminal).await {
                // Closed meanwhile: nothing is left to end.
                tracing::debug!(%terminal, code = error.code(), "a closing tab's session");
            }
        }
    }

    /// The sessions of the tabs `gone`, which left their row, belong to tab `heir` now.
    pub(crate) fn hand_down_sessions(&self, gone: &[TabId], heir: TabId) {
        if gone.is_empty() {
            return;
        }
        for entry in self.terminals().values_mut() {
            if gone.contains(&entry.tab) {
                entry.tab = heir;
            }
        }
    }
}
