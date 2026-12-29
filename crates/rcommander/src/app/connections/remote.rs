//! What the manager opens on a stored connection: "Open in panel" shows the server in the active
//! panel, over SFTP (RC-060-02) or FTP (RC-070-03), "Terminal" or Shift+Enter starts a shell on
//! it (`terminal.open_ssh`, RC-060-03), Enter or a double click does the one its "Opens as" names
//! (RC-120-56), Ctrl+Enter connects as "Connect" does, "Run command..." opens the dialog of one command
//! (RC-060-04). An FTPS connection
//! shows the certificate trusted for its server, which "Forget" removes (`certificates.list`
//! and `certificates.remove`, RC-070-02): the next connection asks again.

use iced::Task;
use rc_db::TrustedCertificate;
use rc_engine::{Command, ConnectionId, ConnectionKind, DefaultView};

use super::{ConnMsg, ConnectionManager, TreeItem, jobs::Then, run};
use crate::app::{App, Effect, Message};

impl ConnectionManager {
    /// Enter or a double click on a connection: it opens in the active panel as its "Opens as"
    /// says (RC-120-56) - the server's files, over SFTP or FTP, or for an SSH connection set to
    /// Terminal a shell on it, as its "Terminal" button starts one.
    pub(super) fn open_connection(&mut self, id: ConnectionId) -> Vec<Effect> {
        match self.opened_by_enter(id) {
            Some(opened) => vec![Effect::Task(Task::done(Message::Connections(opened)))],
            None => Vec::new(),
        }
    }

    /// What Enter does on the connection `id`: "Terminal" or "Open in panel"; `None` when the
    /// tree does not hold it.
    pub(super) fn opened_by_enter(&self, id: ConnectionId) -> Option<ConnMsg> {
        let connection = self.tree.connection(id)?;
        Some(opened(id, connection.kind, connection.default_view))
    }

    /// Shift+Enter in the tree: "Terminal" for the SSH server at the cursor.
    pub(super) fn terminal_key(&mut self) -> Vec<Effect> {
        self.ssh_at_cursor()
            .map(|id| {
                let terminal = Message::Connections(ConnMsg::Terminal(id));
                vec![Effect::Task(Task::done(terminal))]
            })
            .unwrap_or_default()
    }

    /// Ctrl+Enter in the tree: "Connect" for the SSH server at the cursor.
    pub(super) fn connect_key(&mut self) -> Vec<Effect> {
        match self.ssh_at_cursor() {
            Some(id) => self.session_message(ConnMsg::Connect(id)),
            None => Vec::new(),
        }
    }

    /// The SSH server at the tree's cursor; none on another row, where its buttons do not show.
    fn ssh_at_cursor(&self) -> Option<ConnectionId> {
        let Some(TreeItem::Connection(id)) = self.tree.current() else {
            return None;
        };
        self.tree
            .connection(id)
            .is_some_and(|connection| connection.kind == ConnectionKind::Ssh)
            .then_some(id)
    }

    /// The certificates trusted for the server of the FTPS connection `id`; none for another
    /// kind.
    pub(super) fn certificates_of(&self, id: ConnectionId) -> Vec<&TrustedCertificate> {
        let Some(connection) = self.tree.connection(id) else {
            return Vec::new();
        };
        if !matches!(
            connection.kind,
            ConnectionKind::Ftps | ConnectionKind::FtpsImplicit
        ) {
            return Vec::new();
        }
        self.certificates
            .iter()
            .filter(|stored| {
                stored.host.eq_ignore_ascii_case(&connection.host) && stored.port == connection.port
            })
            .collect()
    }

    /// "Forget" at a trusted certificate; the engine's event reads the list again.
    pub(super) fn forget_certificate(&mut self, id: i64) -> Vec<Effect> {
        self.note = None;
        vec![run(Then::Changed, Command::RemoveCertificate { id })]
    }
}

/// Reads the trusted certificates into the open manager.
pub(super) fn list_certificates() -> Effect {
    run(
        Then::Certificates,
        Command::ListCertificates { filter: None },
    )
}

/// What opens the connection `id` as it is set to open: a shell for SSH, else its files.
pub(super) fn opened(id: ConnectionId, kind: ConnectionKind, view: DefaultView) -> ConnMsg {
    if kind == ConnectionKind::Ssh && view == DefaultView::Terminal {
        ConnMsg::Terminal(id)
    } else {
        ConnMsg::Files(id)
    }
}

impl App {
    /// Open in panel, Terminal and Run command: the first two close the manager and act on the
    /// active panel, the third opens its dialog over the manager.
    pub(in crate::app) fn connection_action(&mut self, message: ConnMsg) -> Vec<Effect> {
        let panel = self.active;
        let command = match message {
            ConnMsg::Files(id) => Command::ChangeDrive {
                panel: Some(panel),
                drive: format!("server:{id}"),
            },
            ConnMsg::Terminal(id) => Command::OpenSshTerminal {
                connection_id: id,
                panel: Some(panel),
                cwd: None,
                size: None,
            },
            ConnMsg::RunCommand(id) => {
                let name = self
                    .connections
                    .as_ref()
                    .and_then(|manager| manager.tree.connection(id))
                    .map(|connection| connection.name.clone());
                return self.open_ssh_exec(id, name);
            }
            _ => return Vec::new(),
        };
        let mut effects = self.drop_connections();
        effects.push(Effect::Dispatch(panel, vec![command]));
        effects
    }
}

#[cfg(test)]
#[path = "remote_tests.rs"]
mod tests;
