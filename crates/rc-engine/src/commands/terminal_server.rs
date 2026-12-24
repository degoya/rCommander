//! What a panel shows in place of a shell on an SSH server.
//!
//! Its files are that server's (RC-120-75), over SFTP on the shell's own connection: the folder
//! the shell last reported (with `terminal.panel_follows`, whose meaning is the folder, never the
//! server), else where the panel already is on the server, else the connection's start directory
//! or the login's home. Where a person switched on the connection's files as root (RC-120-78) they
//! are root's. Else SFTP stays the login user's after a `sudo -i`, so a folder it may not read
//! gives the nearest one that opens, announced as [`TerminalChange::FolderRefused`]; the window
//! offers that folder as root then. What the
//! server reports is only ever looked up on that server (RC-080-10). Without SFTP the terminal
//! stays and the command fails: no other place's files stand in for the server's.

use std::path::PathBuf;

use rc_term::TermId;
use rc_vfs::{VfsError, VfsPath};

use super::ssh_terminal::server_path;
use crate::{
    ConnectionId, Engine, EngineError, EngineEvent, PanelId, PanelView, TerminalChange,
    remote::fold, settings::PANEL_FOLLOWS_KEY,
};

/// The running shell on a server that a panel shows.
pub(crate) struct ServerShell {
    pub(super) terminal: TermId,
    pub(crate) connection: ConnectionId,
    /// The folder it last reported, on its server.
    reported: Option<PathBuf>,
}

impl Engine {
    /// The running shell on an SSH server `panel` shows now; `None` while it shows its files or
    /// another terminal.
    pub(crate) fn server_shell(&self, panel: PanelId) -> Option<ServerShell> {
        let terminal = {
            let state = self.state();
            if state.panel(panel).view != PanelView::Terminal {
                return None;
            }
            state.shown[panel.index()]?
        };
        let terminals = self.terminals();
        let entry = terminals.get(&terminal)?;
        let connection = entry.remote.as_ref()?.connection;
        if entry.session.state().is_exited() {
            return None;
        }
        Some(ServerShell {
            terminal,
            connection,
            reported: entry.session.reported_folder(),
        })
    }

    /// `panel` turns from `shell` to the files of its server.
    ///
    /// # Errors
    ///
    /// The server offers no SFTP, or none of its folders can be shown; the panel then keeps its
    /// terminal.
    pub(super) async fn show_server_files(
        &self,
        panel: PanelId,
        shell: &ServerShell,
    ) -> Result<(), EngineError> {
        let announce = self.announces_locked_vault();
        let current = self.state().panel(panel).path.clone();
        let backend = self.chosen_backend(shell.connection).await?;
        let reported = match &shell.reported {
            Some(folder) if self.setting_on(PANEL_FOLLOWS_KEY).await => Some(VfsPath {
                backend: backend.clone(),
                path: fold(&server_path(folder)),
            }),
            _ => None,
        };
        let wanted = match reported {
            Some(folder) => folder,
            None if current.backend == backend => current.clone(),
            None => {
                self.server_wait(self.sftp_start(shell.connection, announce))
                    .await?
            }
        };
        if wanted != current {
            let shown = self.show_nearest(panel, &wanted).await?;
            if shown != wanted {
                self.publish(EngineEvent::Terminal {
                    terminal: shell.terminal,
                    change: TerminalChange::FolderRefused,
                });
            }
        }
        self.set_view(panel, PanelView::Files, None);
        Ok(())
    }

    /// `panel` shows `wanted`, else the nearest folder above it that opens, else the home of the
    /// login (root's, as root); the folder shown.
    pub(crate) async fn show_nearest(
        &self,
        panel: PanelId,
        wanted: &VfsPath,
    ) -> Result<VfsPath, EngineError> {
        // Opened first: a server without SFTP is asked once, not once per folder.
        let sftp = self
            .server_wait(self.open_sftp_backend(&wanted.backend, self.announces_locked_vault()))
            .await?;
        let home = VfsPath {
            backend: wanted.backend.clone(),
            path: sftp.home().to_path_buf(),
        };
        let above = std::iter::successors(Some(wanted.clone()), VfsPath::parent);
        let mut first = None;
        for folder in above.chain([home]) {
            match self.show_path(panel, folder.clone()).await {
                Ok(_) => return Ok(folder),
                Err(error) if is_closed_folder(&error) => {
                    first.get_or_insert(error);
                }
                Err(error) => return Err(error),
            }
        }
        Err(first.unwrap_or(EngineError::BackendUnavailable))
    }
}

/// Whether `error` is about the one folder, so another may open: not the connection's failure.
fn is_closed_folder(error: &EngineError) -> bool {
    matches!(
        error,
        EngineError::Vfs(
            VfsError::NotFound { .. }
                | VfsError::PermissionDenied { .. }
                | VfsError::NotADirectory { .. }
                | VfsError::InvalidPath { .. }
        )
    )
}
