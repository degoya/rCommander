//! A new connection beside a running shell on another server (RC-120-77).
//!
//! A panel that shows a shell on an SSH server keeps it when the person goes to another server -
//! a shell there, its files, a quick connection: that opens in a new tab of the panel, named after
//! its connection while it shows the shell. The new tab comes only once the server answered, so a
//! connection that fails leaves the panel as it was. The same server stays in its tab. A folder of
//! this machine shows its files in the same tab, in the shell's place; the shell runs on.

use std::collections::HashMap;

use rc_term::TermId;
use rc_vfs::{BackendId, VfsPath};

use crate::{
    ConnectionId, Engine, EngineError, Outcome, PanelId, PanelView, TabId, TabView,
    remote::sftp::backend,
};

impl Engine {
    /// `panel` goes to `path`, as a person asked: [`Engine::show_path`], which alone would list
    /// another place behind a server's shell, unseen.
    pub(crate) async fn go_to(
        &self,
        panel: PanelId,
        path: VfsPath,
    ) -> Result<Outcome, EngineError> {
        let Some(shell) = self.server_shell(panel) else {
            return self.show_path(panel, path).await;
        };
        if path.backend == backend(shell.connection) {
            return self.show_path(panel, path).await;
        }
        if path.backend.connection_id().is_some() {
            self.open_vfs(&path, self.announces_locked_vault()).await?;
            self.open_tab_at(panel, path).await?;
        } else {
            self.show_path(panel, path).await?;
            self.set_view(panel, PanelView::Files, None);
        }
        Ok(Outcome::Panel(self.snapshot(Some(panel))))
    }

    /// A new tab of `panel` for a shell on `connection`, when the panel shows the running shell
    /// of another server; else nothing. Its folder is the panel's when that is on this machine,
    /// else the person's home: never the other server's.
    pub(super) async fn tab_beside_shell(
        &self,
        panel: PanelId,
        connection: ConnectionId,
    ) -> Result<(), EngineError> {
        if self
            .server_shell(panel)
            .is_none_or(|shell| shell.connection == connection)
        {
            return Ok(());
        }
        let folder = self.state().panel(panel).path.clone();
        if folder.backend == BackendId::Local && self.open_tab_at(panel, folder).await.is_ok() {
            return Ok(());
        }
        let home = VfsPath::local(crate::workspaces::home_folder());
        self.open_tab_at(panel, home).await.map(|_| ())
    }

    /// The newest running shell on `connection` in any tab of `panel`, while the panel shows the
    /// shell of another server: picked again, a connection goes back to its tab.
    #[must_use]
    pub fn server_shell_beside(&self, panel: PanelId, connection: ConnectionId) -> Option<TermId> {
        self.server_shell(panel)
            .filter(|shell| shell.connection != connection)?;
        self.infos(|owner| owner.panel == panel)
            .into_iter()
            .rev()
            .find(|info| info.connection_id == Some(connection) && !info.state.is_exited())
            .map(|info| info.terminal)
    }

    /// `views` with each tab that shows a shell on a server named after its connection, unless a
    /// person named it; `shells` are the sessions the tabs show in their terminal view.
    pub(crate) fn name_server_tabs(
        &self,
        mut views: Vec<TabView>,
        shells: &HashMap<TabId, TermId>,
    ) -> Vec<TabView> {
        let terminals = self.terminals();
        for view in views.iter_mut().filter(|view| !view.renamed) {
            if let Some(remote) = shells
                .get(&view.id)
                .and_then(|shell| terminals.get(shell)?.remote.as_ref())
            {
                view.title.clone_from(&remote.name);
            }
        }
        views
    }
}
