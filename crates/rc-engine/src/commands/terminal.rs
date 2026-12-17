//! The `terminal.*` commands: local, WSL and SSH shells in sessions the engine owns, each
//! belonging to a folder tab (`terminal_owner.rs`, RC-120-04). Which session a panel shows is
//! `terminal_view.rs`; the SSH shells and their login scripts are `ssh_terminal.rs` and
//! `ssh_login.rs` (RC-060-03).

use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::{Arc, MutexGuard},
    time::Duration,
};

use rc_term::{
    InheritedEnv, Integration, Platform, SessionState, ShellChoice, ShellEnv, ShellProfile,
    TermError, TermId, TermSession, TermSize, WslCwd, WslLaunch, choose_distro, choose_shell,
    local_shells, windows_to_wsl_path, wsl_profiles, wsl_program,
};
use rc_vfs::{BackendId, VfsError, VfsPath, WslDistro};
use serde::{Deserialize, Serialize};

use super::{
    panel::resolve_path,
    ssh_login::{LoginRunCell, LoginScriptRun},
    ssh_terminal::{server_path, ssh_connection_of},
    terminal_owner::Owner,
};
use crate::recover::LockOrRecover as _;
use crate::recover::LogPanic as _;
use crate::{
    ConnectionId, Engine, EngineError, EngineEvent, Outcome, PanelId, TabId, TerminalChange,
    settings::{END_PROGRAMS_KEY, INTEGRATION_KEY},
};

/// How long `terminal.close` waits for the program to end before it answers anyway.
const CLOSE_WAIT: Duration = Duration::from_secs(3);

/// A session and the folder tab it belongs to.
pub(crate) struct Terminal {
    pub(super) session: Arc<TermSession>,
    pub(super) tab: TabId,
    /// What a shell on an SSH server has besides.
    pub(super) remote: Option<Remote>,
    /// The clipboard images pasted as paths (`terminal_image.rs`), removed when it goes.
    pub(super) images: Vec<VfsPath>,
}

/// An SSH terminal's connection and its login script's run.
pub(crate) struct Remote {
    pub(super) connection: ConnectionId,
    /// The connection's name when the shell started: its tab's title (RC-120-77).
    pub(super) name: String,
    pub(super) login: LoginRunCell,
}

/// A terminal session as commands answer it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TerminalInfo {
    pub terminal: TermId,
    /// The panel of the folder tab it belongs to (RC-120-04).
    pub panel: PanelId,
    pub title: String,
    /// The shell id it runs (`terminal.list` names them).
    pub shell: String,
    /// The session's folder.
    pub cwd: PathBuf,
    pub rows: u16,
    pub cols: u16,
    pub state: SessionState,
    /// The SSH connection of a shell on a server (`terminal.open_ssh`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connection_id: Option<ConnectionId>,
    /// The run of the connection's login script, when it has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub login_script: Option<LoginScriptRun>,
    /// In the answer of `terminal.open` only: the i18n key of a hint for the status line, why a
    /// WSL shell starts in its home and not in the folder (`terminal.wsl.home_*`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notice: Option<String>,
    /// Whether it is the session its tab shows in its terminal view (or will show again when the
    /// tab turns from its files back to its terminal, or is shown again; RC-120-04).
    pub shown: bool,
}

impl TerminalInfo {
    /// `entry` as its tab `owner` holds it; a session whose tab is gone - only while the tab's
    /// close ends it - counts as the left panel's, not shown.
    fn of(entry: &Terminal, owner: Option<Owner>) -> Self {
        let info = entry.session.info();
        let remote = entry.remote.as_ref();
        Self {
            terminal: info.id,
            panel: owner.map_or(PanelId::Left, |owner| owner.panel),
            title: info.title,
            shell: info.shell,
            cwd: info.cwd,
            rows: info.size.rows,
            cols: info.size.cols,
            state: info.state,
            connection_id: remote.map(|remote| remote.connection),
            login_script: remote.and_then(|remote| remote.login.get()),
            notice: None,
            shown: owner.is_some_and(|owner| owner.shown == Some(info.id)),
        }
    }
}

impl Engine {
    /// A terminal session's own handle, for the panel widget that renders it.
    #[must_use]
    pub fn terminal_session(&self, terminal: TermId) -> Option<Arc<TermSession>> {
        self.terminals()
            .get(&terminal)
            .map(|entry| Arc::clone(&entry.session))
    }

    /// The SSH connection a terminal session runs on; `None` for a local or WSL shell, and for
    /// a session that is gone (RC-100-51: its colours are the connection's theme's).
    #[must_use]
    pub fn terminal_connection(&self, terminal: TermId) -> Option<ConnectionId> {
        self.terminals()
            .get(&terminal)
            .and_then(|entry| entry.remote.as_ref().map(|remote| remote.connection))
    }

    /// The WSL distribution a terminal session's shell runs in; `None` for a local or SSH shell,
    /// a WSL shell of WSL's default when its name was not known, and a session that is gone
    /// (RC-100-56: its colours are the distribution's theme's).
    #[must_use]
    pub fn terminal_distro(&self, terminal: TermId) -> Option<String> {
        let session = self.terminal_session(terminal)?;
        session.wsl_distro()
    }

    /// `terminal.open`: a local or WSL shell in `cwd` (resolved against the panel's folder), or
    /// in the panel's folder. The panel shows it at once, in place of its files or of the session
    /// it showed; an MCP client's terminal appears where the person looks.
    pub(crate) async fn open_terminal(
        &self,
        panel: Option<PanelId>,
        shell: Option<String>,
        distro: Option<String>,
        cwd: Option<&str>,
        size: Option<TermSize>,
    ) -> Result<Outcome, EngineError> {
        let id = self.resolve(panel);
        let folder = self.state().panel(id).path.clone();
        let start = match cwd {
            Some(target) => resolve_path(&folder, target),
            None => folder,
        };
        self.open_terminal_in(id, start, shell, distro, size).await
    }

    /// A local or WSL shell in the folder `start`, shown by `id` (`terminal.open`,
    /// `panel.open_terminal_here`); with the shell integration when the setting says so. Asked
    /// for no shell, a folder in a WSL distribution's share opens that distribution's shell
    /// ([`choose_shell`]). On an SFTP panel's folder it is a shell on that server
    /// (`terminal.open_ssh`, RC-060-03).
    pub(crate) async fn open_terminal_in(
        &self,
        id: PanelId,
        start: VfsPath,
        shell: Option<String>,
        distro: Option<String>,
        size: Option<TermSize>,
    ) -> Result<Outcome, EngineError> {
        if let Some(connection) = ssh_connection_of(&start.backend) {
            // An SFTP panel's terminal is a shell on its server, in the panel's folder.
            let folder = server_path(&start.path);
            return self
                .open_ssh_terminal(Some(id), connection, Some(folder), size)
                .await;
        }
        if start.backend != BackendId::Local {
            return Err(EngineError::BackendUnavailable);
        }
        let size = match size {
            Some(size) => TermSize::new(size.rows, size.cols)?,
            None => TermSize::default(),
        };
        let shell = match choose_shell(shell.as_deref(), distro.as_deref(), &start.path) {
            ShellChoice::Wsl(distro) => {
                return self.open_wsl(id, start, distro.as_deref(), size).await;
            }
            ShellChoice::Local(shell) => shell,
        };
        self.require_folder(&start).await?;
        let shells = off_runtime(|| Ok(local_shells())).await?;
        let profile = match shell {
            Some(name) => shells
                .into_iter()
                .find(|profile| profile.id == name)
                .ok_or(TermError::UnknownShell(name))?,
            None => self
                .default_shell(shells)
                .await
                .ok_or_else(|| TermError::UnknownShell(String::new()))?,
        };
        let integration = if self.setting_on(INTEGRATION_KEY).await {
            let zsh_dir = if profile.id == "zsh" {
                off_runtime(|| Ok(zsh_dir())).await?
            } else {
                None
            };
            Integration::local(&profile.id, &InheritedEnv::from_env(), zsh_dir.as_deref())
        } else {
            None
        };
        let end_programs = self.setting_on(END_PROGRAMS_KEY).await;
        let folder = start.path;
        let session = off_runtime(move || {
            TermSession::open_local_with(
                TermId::next(),
                &profile,
                folder,
                size,
                integration.as_ref(),
                end_programs,
            )
        })
        .await?;
        Ok(self.adopt(Arc::new(session), id, None, None))
    }

    /// A WSL shell of `distro` (WSL's default when `None`) in the Linux path of `start`, or in
    /// its home when `start` has none there.
    async fn open_wsl(
        &self,
        panel: PanelId,
        start: VfsPath,
        distro: Option<&str>,
        size: TermSize,
    ) -> Result<Outcome, EngineError> {
        let installed = self.installed_distros().await;
        let names: Vec<String> = installed.iter().map(|known| known.name.clone()).collect();
        let chosen = choose_distro(&names, distro)?;
        let target = chosen.or_else(|| {
            installed
                .iter()
                .find(|known| known.is_default)
                .map(|known| known.name.clone())
        });
        let cwd = windows_to_wsl_path(&start.path, target.as_deref());
        if matches!(cwd, WslCwd::Path(_)) {
            self.require_folder(&start).await?;
        }
        let notice = cwd.notice_key().map(str::to_owned);
        // The default spelled out: the same shell, and the session knows the distribution's
        // share for the folders the shell reports.
        let program = wsl_program(&ShellEnv::from_env());
        // Asked once per distribution and run: a csh family shell quotes `!` its own way.
        let syntax = rc_term::wsl_login_syntax(&program, target.as_deref()).await;
        let launch = WslLaunch {
            program,
            distro: target,
            cwd,
            syntax,
        };
        let integration = if self.setting_on(INTEGRATION_KEY).await {
            Some(Integration::wsl(&InheritedEnv::from_env()))
        } else {
            None
        };
        let end_programs = self.setting_on(END_PROGRAMS_KEY).await;
        let folder = start.path;
        let session = off_runtime(move || {
            TermSession::open_wsl_with(
                TermId::next(),
                &launch,
                folder,
                size,
                integration.as_ref(),
                end_programs,
            )
        })
        .await?;
        Ok(self.adopt(Arc::new(session), panel, notice, None))
    }

    /// The installed WSL distributions; none when they cannot be read.
    async fn installed_distros(&self) -> Vec<WslDistro> {
        self.inner.wsl.distros().await.unwrap_or_else(|error| {
            tracing::warn!(%error, "the WSL distributions cannot be read");
            Vec::new()
        })
    }

    /// Fails unless `start` is an existing folder.
    async fn require_folder(&self, start: &VfsPath) -> Result<(), EngineError> {
        let entry = self.vfs(start)?.stat(&start.path).await?;
        if entry.is_dir_like() {
            Ok(())
        } else {
            Err(VfsError::NotADirectory {
                path: start.path.clone(),
            }
            .into())
        }
    }

    /// Keeps a started session for the tab `panel` shows, shows it there and announces it.
    pub(super) fn adopt(
        &self,
        session: Arc<TermSession>,
        panel: PanelId,
        notice: Option<String>,
        remote: Option<Remote>,
    ) -> Outcome {
        self.watch_terminal(&session);
        let terminal = session.id();
        let tab = self.active_tab_of(panel);
        let entry = Terminal {
            session: Arc::clone(&session),
            tab,
            remote,
            images: Vec::new(),
        };
        let info = TerminalInfo::of(&entry, None);
        self.terminals().insert(terminal, entry);
        self.publish_terminal(terminal, TerminalChange::Opened);
        self.show_in_tab(tab, terminal);
        if session.state().is_exited() {
            // It ended before the watcher could find it in the list.
            self.terminal_ended(terminal);
        }
        let owner = self.state().owner(tab);
        Outcome::Terminal(TerminalInfo {
            notice,
            state: session.state(),
            panel: owner.map_or(panel, |owner| owner.panel),
            shown: owner.is_some_and(|owner| owner.shown == Some(terminal)),
            ..info
        })
    }

    /// `terminal.close`: ends the program, waits a moment for it, forgets the session. A tab
    /// that showed it shows its next running session, or its files.
    pub(crate) async fn close_terminal(&self, terminal: TermId) -> Result<Outcome, EngineError> {
        let removed = self.terminals().remove(&terminal);
        let mut entry = removed.ok_or(TermError::NotFound(terminal))?;
        self.remove_images(std::mem::take(&mut entry.images));
        self.session_gone(terminal, entry.tab);
        entry.session.shutdown();
        if tokio::time::timeout(CLOSE_WAIT, entry.session.wait_exit())
            .await
            .is_err()
        {
            tracing::warn!(%terminal, "the terminal's program did not end in time");
        }
        let info = TerminalInfo {
            shown: false,
            ..TerminalInfo::of(&entry, self.state().owner(entry.tab))
        };
        self.publish_terminal(terminal, TerminalChange::Closed);
        Ok(Outcome::Terminal(info))
    }

    /// `terminal.send_input`.
    pub(crate) fn send_input(
        &self,
        terminal: TermId,
        text: String,
    ) -> Result<Outcome, EngineError> {
        let (session, _) = self.terminal(terminal)?;
        session.write(text.into_bytes())?;
        Ok(Outcome::Terminal(self.info(terminal)?))
    }

    /// `terminal.read_screen`.
    pub(crate) fn read_screen(
        &self,
        terminal: TermId,
        scrollback: usize,
    ) -> Result<Outcome, EngineError> {
        let (session, _) = self.terminal(terminal)?;
        Ok(Outcome::Screen {
            terminal,
            state: session.state(),
            screen: session.screen(scrollback),
        })
    }

    /// `terminal.list`: the sessions, then the local shells and one WSL profile per installed
    /// distribution.
    pub(crate) async fn list_terminals(&self) -> Outcome {
        let terminals = self.infos(|_| true);
        let names: Vec<String> = self
            .installed_distros()
            .await
            .into_iter()
            .map(|known| known.name)
            .collect();
        let mut shells: Vec<ShellProfile> =
            off_runtime(|| Ok(local_shells())).await.unwrap_or_default();
        shells.extend(wsl_profiles(
            Platform::CURRENT,
            &ShellEnv::from_env(),
            &names,
        ));
        Outcome::Terminals { terminals, shells }
    }

    /// The sessions of the tabs `wanted` accepts, oldest first.
    pub(super) fn infos(&self, wanted: impl Fn(&Owner) -> bool) -> Vec<TerminalInfo> {
        // Read first: the state and the sessions are never locked together.
        let owners = self.state().owners();
        self.terminals()
            .values()
            .filter_map(|entry| {
                let owner = owners.get(&entry.tab)?;
                wanted(owner).then(|| TerminalInfo::of(entry, Some(*owner)))
            })
            .collect()
    }

    /// A session as commands answer it, any tab's (RC-120-04: the window finds an ended
    /// session of a tab it does not show).
    #[must_use]
    pub fn terminal_info(&self, terminal: TermId) -> Option<TerminalInfo> {
        // Read first: the state and the sessions are never locked together.
        let owners = self.state().owners();
        self.terminals()
            .get(&terminal)
            .map(|entry| TerminalInfo::of(entry, owners.get(&entry.tab).copied()))
    }

    /// A session as commands answer it.
    fn info(&self, terminal: TermId) -> Result<TerminalInfo, EngineError> {
        self.terminal_info(terminal)
            .ok_or_else(|| TermError::NotFound(terminal).into())
    }

    pub(super) fn terminals(&self) -> MutexGuard<'_, BTreeMap<TermId, Terminal>> {
        self.inner.terminals.lock_or_recover("terminal.terminals")
    }

    /// A session and the tab it belongs to.
    pub(super) fn terminal(
        &self,
        terminal: TermId,
    ) -> Result<(Arc<TermSession>, TabId), EngineError> {
        self.terminals()
            .get(&terminal)
            .map(|entry| (Arc::clone(&entry.session), entry.tab))
            .ok_or_else(|| TermError::NotFound(terminal).into())
    }

    fn publish_terminal(&self, terminal: TermId, change: TerminalChange) {
        self.publish(EngineEvent::Terminal { terminal, change });
    }
}

/// `start` on the blocking pool (RC-080-46): looking for shells, writing zsh's integration and
/// starting a shell in a pseudo-terminal are system calls that may wait, never on the runtime's
/// threads. The session's pump still runs on the runtime: the blocking pool is inside it.
async fn off_runtime<T: Send + 'static>(
    start: impl FnOnce() -> Result<T, TermError> + Send + 'static,
) -> Result<T, TermError> {
    tokio::task::spawn_blocking(start)
        .await
        .log_panic("engine.terminal_start")
        .unwrap_or_else(|join| Err(TermError::Pty(join.to_string())))
}

/// The folder zsh's integration lives in (`<data>/shell-integration/zsh`), written when needed;
/// `None` when there is no data folder or it cannot be written.
fn zsh_dir() -> Option<PathBuf> {
    let base = shell_integration(&rc_db::location().ok()?)?;
    rc_term::zsh_dotdir(&base)
        .map_err(|error| tracing::warn!(%error, "zsh's shell integration cannot be written"))
        .ok()
}

/// Beside a portable copy's data, else in the platform's local data folder (RC-100-95).
fn shell_integration(location: &rc_db::DataLocation) -> Option<PathBuf> {
    Some(location.local_dir()?.join("shell-integration"))
}

#[cfg(test)]
#[path = "terminal_tests.rs"]
mod tests;
