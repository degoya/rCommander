//! Which terminal a panel shows: `panel.toggle_terminal`, `panel.show_files`, `terminal.show`,
//! `terminal.maximize`, and what a panel shows after its shell ended or was closed.
//!
//! A folder tab shows its files or one of its own terminal sessions ([`PanelView`], RC-120-04);
//! the panel shows its active tab's. The session a tab shows is kept while it shows its files,
//! so the toggle returns to the same shell; when that session ends or is closed, the tab shows
//! its newest other running session, or its files when it has none - a tab the panel does not
//! show only keeps that for when it is shown again. Turning to the terminal sends the shell to
//! the panel's folder, turning back shows the shell's folder in the panel, each as its setting
//! says (`terminal_sync.rs`, RC-040-04); a tab switch sends no shell anywhere.

use rc_term::{TermError, TermId};
use rc_vfs::{BackendId, VfsPath};

use super::{ssh_terminal::ssh_connection_of, terminal::Terminal};
use crate::{
    Engine, EngineError, EngineEvent, Outcome, PanelChange, PanelId, PanelView, TabId, TerminalInfo,
};

impl Engine {
    /// The session `panel` shows in its terminal view, or will show when it turns to it again:
    /// its active tab's.
    #[must_use]
    pub fn shown_terminal(&self, panel: PanelId) -> Option<TermId> {
        self.state().shown[panel.index()]
    }

    /// The terminal sessions of the tab `panel` shows, oldest first: the tabs of its terminal
    /// view and of Ctrl+Shift+A (RC-120-04).
    #[must_use]
    pub fn panel_terminals(&self, panel: PanelId) -> Vec<TerminalInfo> {
        self.infos(|owner| owner.panel == panel && owner.active)
    }

    /// `terminal.find`: announces the search for `terminal`, or the one the active panel shows in
    /// place of its files; without one it does nothing.
    pub(crate) fn find_in_terminal(&self, terminal: Option<TermId>) -> Outcome {
        let panel = self.resolve(None);
        let shown = terminal.or_else(|| {
            let shows = self.state().panel(panel).view == PanelView::Terminal;
            self.shown_terminal(panel).filter(|_| shows)
        });
        if let Some(terminal) = shown {
            self.publish(EngineEvent::FindInTerminal { terminal });
        }
        Outcome::Panel(self.snapshot(Some(panel)))
    }

    /// `panel.toggle_terminal`: a panel showing its files shows its terminal - the session it
    /// showed if that still runs and fits the folder, else its newest running one that fits,
    /// else a new shell in the panel's folder (the distribution's in a WSL share, else the
    /// default profile; the sessions that do not fit stay as tabs); a panel showing its
    /// terminal shows its files, and the shell keeps running.
    pub(crate) async fn toggle_terminal(
        &self,
        panel: Option<PanelId>,
    ) -> Result<Outcome, EngineError> {
        let id = self.resolve(panel);
        if self.state().panel(id).view == PanelView::Terminal {
            return self.show_files(Some(id)).await;
        }
        let folder = self.state().panel(id).path.clone();
        let tab = self.active_tab_of(id);
        match self.running_session(tab, |entry| fits(entry, &folder)) {
            Some(terminal) => {
                self.set_view(id, PanelView::Terminal, Some(terminal));
                self.terminal_follows_panel(id).await;
                Ok(Outcome::Panel(self.snapshot(Some(id))))
            }
            None => {
                self.open_terminal_in(id, folder, None, None, None).await?;
                Ok(Outcome::Panel(self.snapshot(Some(id))))
            }
        }
    }

    /// `terminal.maximize` (RC-040-05): the window is asked to lay the panel's terminal over both
    /// panels, or to show both again. A panel showing its files turns to its terminal first, as
    /// `panel.toggle_terminal` does (a shell starts when none fits); the toggle is the window's.
    pub(crate) async fn maximize_terminal(
        &self,
        panel: Option<PanelId>,
    ) -> Result<Outcome, EngineError> {
        let id = self.resolve(panel);
        if self.state().panel(id).view != PanelView::Terminal {
            self.toggle_terminal(Some(id)).await?;
        }
        self.publish(EngineEvent::MaximizeTerminal { panel: id });
        Ok(Outcome::Panel(self.snapshot(Some(id))))
    }

    /// `panel.show_files`: the panel shows its files - in the folder its shell last reported,
    /// when it follows the terminal; its terminal keeps running. Behind a shell on an SSH server
    /// they are that server's files (`terminal_server.rs`, RC-120-75).
    ///
    /// # Errors
    ///
    /// The shell's server shows no files; the panel keeps its terminal.
    pub(crate) async fn show_files(&self, panel: Option<PanelId>) -> Result<Outcome, EngineError> {
        let id = self.resolve(panel);
        if let Some(shell) = self.server_shell(id) {
            self.show_server_files(id, &shell).await?;
            return Ok(Outcome::Panel(self.snapshot(Some(id))));
        }
        let was_terminal = self.state().panel(id).view == PanelView::Terminal;
        self.set_view(id, PanelView::Files, None);
        if was_terminal {
            self.panel_follows_terminal(id).await;
        }
        Ok(Outcome::Panel(self.snapshot(Some(id))))
    }

    /// `terminal.show`: the panel the session belongs to shows it, in the tab it belongs to -
    /// shown first when the panel shows another (RC-120-04).
    ///
    /// # Errors
    ///
    /// `terminal_not_found`, or `terminal_exited` for a session whose program has ended; the
    /// tab's own errors when it cannot be shown.
    pub(crate) async fn show_terminal(&self, terminal: TermId) -> Result<Outcome, EngineError> {
        let (session, tab) = self.terminal(terminal)?;
        if session.state().is_exited() {
            return Err(TermError::Exited.into());
        }
        let owner = self.state().owner(tab);
        let owner = owner.ok_or(TermError::NotFound(terminal))?;
        let panel = owner.panel;
        if !owner.active {
            self.select_tab(Some(panel), tab).await?;
        }
        let turned = self.state().panel(panel).view == PanelView::Files;
        self.set_view(panel, PanelView::Terminal, Some(terminal));
        if turned {
            // Only a panel turning from its files: a tab switch leaves each shell where it is.
            self.terminal_follows_panel(panel).await;
        }
        Ok(Outcome::Panel(self.snapshot(Some(panel))))
    }

    /// `panel` shows `view`, and `terminal` in its terminal view when one is given.
    pub(crate) fn set_view(
        &self,
        id: PanelId,
        view: PanelView,
        terminal: Option<TermId>,
    ) -> Outcome {
        let snapshot = {
            let mut state = self.state();
            let active = state.active == id;
            if terminal.is_some() {
                state.shown[id.index()] = terminal;
            }
            let panel = state.panel_mut(id);
            panel.view = view;
            panel.snapshot(id, active)
        };
        self.publish(EngineEvent::Panel {
            panel: id,
            change: PanelChange::View,
        });
        Outcome::Panel(snapshot)
    }

    /// Tab `tab` shows its terminal with the session `terminal`: the panel when it shows the tab,
    /// announced; else the tab keeps it for when it is shown again.
    pub(super) fn show_in_tab(&self, tab: TabId, terminal: TermId) {
        let shown = {
            let mut state = self.state();
            let Some(look) = state.tab_look(tab) else {
                return;
            };
            *look.view = PanelView::Terminal;
            *look.shown = Some(terminal);
            look.active.then_some(look.panel)
        };
        if let Some(panel) = shown {
            self.publish(EngineEvent::Panel {
                panel,
                change: PanelChange::View,
            });
        }
    }

    /// The program of `terminal` ended: its tab turns away from it.
    pub(super) fn terminal_ended(&self, terminal: TermId) {
        let ended = self
            .terminals()
            .get_mut(&terminal)
            .map(|entry| (entry.tab, std::mem::take(&mut entry.images)));
        let Some((tab, images)) = ended else {
            // Closed already; the close turned the tab.
            return;
        };
        self.remove_images(images);
        self.session_gone(terminal, tab);
    }

    /// After `terminal` of `tab` ended or was closed: a tab that showed it shows its newest
    /// other running session, or its files when it has none. Only a tab the panel shows changes
    /// what the panel shows (RC-120-04).
    pub(super) fn session_gone(&self, terminal: TermId, tab: TabId) {
        let owner = self.state().owner(tab);
        if owner.is_none_or(|owner| owner.shown != Some(terminal)) {
            return;
        }
        let next = self.running_session(tab, |entry| entry.session.id() != terminal);
        let shown = {
            let mut state = self.state();
            let Some(look) = state.tab_look(tab) else {
                return;
            };
            if *look.shown != Some(terminal) {
                // Another command chose a session meanwhile.
                return;
            }
            *look.shown = next;
            if next.is_none() {
                *look.view = PanelView::Files;
            }
            look.active.then_some(look.panel)
        };
        if let Some(panel) = shown {
            self.publish(EngineEvent::Panel {
                panel,
                change: PanelChange::View,
            });
        }
    }

    /// The session `tab` should show: the one it shows while that runs, else its newest running
    /// one; only sessions `wanted` accepts.
    fn running_session(&self, tab: TabId, wanted: impl Fn(&Terminal) -> bool) -> Option<TermId> {
        let shown = self.state().owner(tab).and_then(|owner| owner.shown);
        let running: Vec<TermId> = self
            .terminals()
            .values()
            .filter(|entry| entry.tab == tab && !entry.session.state().is_exited())
            .filter(|&entry| wanted(entry))
            .map(|entry| entry.session.id())
            .collect();
        shown
            .filter(|terminal| running.contains(terminal))
            .or_else(|| running.last().copied())
    }
}

/// Whether the toggle may show `entry` for the panel folder `folder`: a local or WSL shell only
/// in a folder of its own system (or the one it is in), so a PowerShell tab is not reused in a
/// WSL share nor a WSL shell on a Windows folder - a fitting shell opens beside it. An SSH shell
/// and a panel on a server keep the old rule, any running session - but never the shell of
/// another server than the panel's, whose files the way back would show (RC-120-75).
fn fits(entry: &Terminal, folder: &VfsPath) -> bool {
    if let (Some(remote), Some(server)) = (&entry.remote, ssh_connection_of(&folder.backend)) {
        return remote.connection == server;
    }
    folder.backend != BackendId::Local
        || entry.remote.is_some()
        || entry.session.fits_folder(&folder.path)
}

#[cfg(test)]
#[path = "terminal_view_tests.rs"]
mod tests;
