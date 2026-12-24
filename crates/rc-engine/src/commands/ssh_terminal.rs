//! `terminal.open_ssh` (RC-060-03): a shell on an SSH server in a panel's terminal, beside the
//! local and WSL shells of `terminal.rs`.
//!
//! The terminal is a channel of the connection's pooled session ([`Engine::ssh_channel`]), so an
//! SFTP panel and a terminal on one server share a TCP connection; the channel gets a PTY of the
//! terminal's size with `TERM=xterm-256color` and a shell, and `rc_term::spawn_ssh` drives it -
//! window-change on a resize, the terminal's end with the channel's or the connection's. A
//! connection with a login script runs it first (`ssh_login.rs`). A start folder - the SFTP
//! panel's, the one asked for, else the connection's own - is a `cd` typed into the shell, quoted
//! for a POSIX shell, after the script.

use std::{
    path::{Component, Path, PathBuf},
    sync::Arc,
};

use rc_remote::ssh::start_pty_shell;
use rc_term::{DEFAULT_SCROLLBACK, SessionOptions, TermId, TermSession, TermSize, spawn_ssh, tap};
use rc_vfs::{BackendId, VfsError};

use super::{ssh_login::LoginRunCell, terminal::Remote};
use crate::{
    Connection, ConnectionId, ConnectionKind, Engine, EngineError, LoginScriptId, Outcome, PanelId,
    SessionChannel, SessionError,
};

/// The terminal type the server is told.
pub const SSH_TERM: &str = "xterm-256color";

/// The shell id of an SSH terminal in `terminal.list`.
pub const SSH_SHELL: &str = "ssh";

impl Engine {
    /// `terminal.open_ssh`: a shell on the server of `connection` in `panel` (the active one by
    /// default), which shows it at once.
    pub(crate) async fn open_ssh_terminal(
        &self,
        panel: Option<PanelId>,
        connection: ConnectionId,
        cwd: Option<String>,
        size: Option<TermSize>,
    ) -> Result<Outcome, EngineError> {
        let panel = self.resolve(panel);
        let size = match size {
            Some(size) => TermSize::new(size.rows, size.cols)?,
            None => TermSize::default(),
        };
        let record = self.db()?.connection(connection).await?;
        if record.kind != ConnectionKind::Ssh {
            return Err(EngineError::Session(SessionError::ConnectionNotSsh {
                id: connection,
            }));
        }
        let opened = self.open_shell_on(panel, &record, cwd, size).await;
        self.forget_typed_password(connection, &opened);
        opened
    }

    /// The shell of [`Engine::open_ssh_terminal`], the request checked.
    async fn open_shell_on(
        &self,
        panel: PanelId,
        record: &Connection,
        cwd: Option<String>,
        size: TermSize,
    ) -> Result<Outcome, EngineError> {
        let connection = record.id;
        let cwd = cwd
            .or_else(|| record.start_directory.clone())
            .filter(|folder| !folder.trim().is_empty());
        // Refused before anything reaches the server.
        let then = cwd.as_deref().map(cd_command).transpose()?;
        let login = match record.login_script_id {
            Some(script) => Some(self.prepare_login(LoginScriptId(script), record).await?),
            None => None,
        };
        // Escape stops this wait as a panel's (RC-130-39).
        let SessionChannel { channel, lease } = self
            .server_wait(self.shell_channel(connection, size))
            .await?;
        let spawned = spawn_ssh(channel, lease);
        let (spawned, tapped) = match login {
            Some(_) => {
                let (spawned, tapped) = tap(spawned);
                (spawned, Some(tapped))
            }
            None => (spawned, None),
        };
        let session = Arc::new(TermSession::start(
            TermId::next(),
            spawned,
            SessionOptions {
                title: record.name.clone(),
                shell: SSH_SHELL.to_owned(),
                cwd: PathBuf::from(cwd.as_deref().unwrap_or("~")),
                size,
                scrollback: DEFAULT_SCROLLBACK,
            },
        ));
        session.runs_on_server();
        let name = record.name.clone();
        let cell = LoginRunCell::default();
        match (login, tapped) {
            (Some(login), Some(tapped)) => {
                // Held before anyone else sees the session: no key reaches the server first.
                self.start_login(&session, tapped, login, &cell, then);
            }
            _ => {
                if let Some(then) = then {
                    session.write(then)?;
                }
            }
        }
        let remote = Remote {
            connection,
            name,
            login: cell,
        };
        if let Err(error) = self.tab_beside_shell(panel, connection).await {
            session.shutdown();
            return Err(error);
        }
        Ok(self.adopt(session, panel, None, Some(remote)))
    }

    /// A channel to `connection`'s server with a shell in a PTY of `size` on it.
    async fn shell_channel(
        &self,
        connection: ConnectionId,
        size: TermSize,
    ) -> Result<SessionChannel, EngineError> {
        let mut opened = self.ssh_channel(connection).await?;
        start_pty_shell(
            &mut opened.channel,
            SSH_TERM,
            u32::from(size.cols),
            u32::from(size.rows),
        )
        .await?;
        Ok(opened)
    }
}

/// The SSH connection whose server a panel on `backend` lists: an SFTP panel's.
pub(crate) fn ssh_connection_of(backend: &BackendId) -> Option<ConnectionId> {
    match backend {
        BackendId::Sftp { connection_id, .. } => Some(ConnectionId(*connection_id)),
        _ => None,
    }
}

/// An SFTP panel's folder as the server spells it: the components joined with `/`, so a path
/// Windows joined with `\` still names the server's folder.
pub(crate) fn server_path(path: &Path) -> String {
    let mut text = String::new();
    for component in path.components() {
        match component {
            Component::RootDir => text.push('/'),
            Component::Normal(name) => {
                if !text.is_empty() && !text.ends_with('/') {
                    text.push('/');
                }
                text.push_str(&name.to_string_lossy());
            }
            Component::ParentDir => {
                if !text.is_empty() && !text.ends_with('/') {
                    text.push('/');
                }
                text.push_str("..");
            }
            Component::CurDir | Component::Prefix(_) => {}
        }
    }
    if text.is_empty() {
        text.push('/');
    }
    text
}

/// `cd` into `folder` and Enter, the folder quoted for a POSIX shell: in single quotes, each `'`
/// in it as `'\''`, so spaces, quotes, `$` and backslashes arrive as they are.
///
/// # Errors
///
/// `invalid_path` for a folder with a control character (CR, LF, ESC, Ctrl+C, DEL, C1): no
/// quoting holds one back on an interactive line - it would end the line early or press keys of
/// its own - so nothing is typed.
pub fn cd_command(folder: &str) -> Result<Vec<u8>, EngineError> {
    if folder.chars().any(char::is_control) {
        return Err(VfsError::InvalidPath {
            path: PathBuf::from(folder.escape_debug().to_string()),
            reason: "a control character cannot be typed into the shell",
        }
        .into());
    }
    // The server's shell is not known: a Windows OpenSSH server starts cmd, where single quotes
    // quote nothing and `&`, `|`, `<`, `>`, `^` and `%` run or expand - `x&calc&` would start a
    // program. Such a folder is not typed at all.
    if folder.chars().any(|c| CMD_SPECIAL.contains(c)) {
        return Err(VfsError::InvalidPath {
            path: PathBuf::from(folder),
            reason: "a character another shell than a POSIX one runs cannot be typed safely",
        }
        .into());
    }
    // `--`: a folder `-P` or `-` is a folder, not an option or the previous directory.
    Ok(format!("cd -- {}\r", shell_quote(folder)).into_bytes())
}

/// What cmd runs or expands outside quotes of its own, which a folder typed at an unknown
/// shell must not hold.
const CMD_SPECIAL: &str = "&|<>^%";

/// `text` as one word of a POSIX shell.
#[must_use]
pub fn shell_quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

#[cfg(test)]
#[path = "ssh_terminal_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "ssh_terminal_login_tests.rs"]
mod login_tests;

#[cfg(test)]
#[path = "ssh_terminal_follow_tests.rs"]
mod follow_tests;

#[cfg(test)]
#[path = "ssh_terminal_fault_tests.rs"]
mod fault_tests;

#[cfg(test)]
#[path = "ssh_terminal_prompt_tests.rs"]
mod prompt_tests;

#[cfg(test)]
#[path = "ssh_terminal_server_tests.rs"]
mod server_tests;

#[cfg(test)]
#[path = "ssh_terminal_beside_tests.rs"]
mod beside_tests;

#[cfg(test)]
#[path = "ssh_terminal_password_tests.rs"]
mod password_tests;
