//! What the connection tree refuses or fails at, each with a stable code.

use crate::{
    DbError,
    connections::{AuthMethod, ConnectionId, ConnectionKind, CredentialId, FolderId, ProxyId},
};

/// A refused or failed change to the connection tree.
///
/// [`ConnectionError::code`] is the stable form the GUI looks its message up under
/// (`error.<code>`) and the MCP server answers with. A code never changes once released.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum ConnectionError {
    /// No connection has this id.
    #[error("there is no connection with id {id}")]
    ConnectionNotFound { id: ConnectionId },
    /// No folder has this id.
    #[error("there is no connection folder with id {id}")]
    FolderNotFound { id: FolderId },
    /// No shared credential has this id (RC-050-12).
    #[error("there is no shared credential with id {id}")]
    CredentialNotFound { id: CredentialId },
    /// A name is empty or blank.
    #[error("a name must not be empty")]
    NameEmpty,
    /// Another connection in the folder, or another folder in the parent, has this name
    /// (ignoring ASCII case).
    #[error("the name {name:?} is already taken in this folder")]
    NameTaken { name: String },
    /// The host is empty or blank.
    #[error("the host must not be empty")]
    HostEmpty,
    /// The host contains whitespace or a control character.
    #[error("a host contains no spaces or control characters")]
    HostInvalid,
    /// The port is outside 1 to 65535.
    #[error("port {port} is outside 1 to 65535")]
    PortInvalid { port: i64 },
    /// A folder would move into itself or one of its own subfolders.
    #[error("a folder cannot move into itself or one of its subfolders")]
    FolderCycle,
    /// The folders would nest deeper than [`super::MAX_DEPTH`].
    #[error("folders nest at most {max} levels deep")]
    FolderTooDeep { max: usize },
    /// A folder to delete still holds something, and the delete is not recursive.
    #[error("folder {id} is not empty; delete it recursively or empty it first")]
    FolderNotEmpty { id: FolderId },
    /// The auth method is not one the connection's kind can log in with (FTP: password or
    /// anonymous; SSH: anything but anonymous).
    #[error("a {} connection cannot log in with {}", .kind.as_str(), .auth_method.as_str())]
    AuthUnsupported {
        kind: ConnectionKind,
        auth_method: AuthMethod,
    },
    /// An FTP connection logs in with a password and names no user.
    #[error("an FTP connection that logs in with a password needs a user name")]
    UsernameEmpty,
    /// The default view is one the connection's kind has not: FTP opens no terminal.
    #[error("a {} connection opens only as files", .kind.as_str())]
    ViewUnsupported { kind: ConnectionKind },
    /// A name, user name or start directory holds a control character (a line break, an escape):
    /// it would be typed into a terminal or sent to a server as it is.
    #[error("the {field} contains a control character")]
    ControlCharacter { field: &'static str },
    /// A name, host or user name is longer than [`super::MAX_TEXT_CHARS`] characters.
    #[error("the {field} is longer than {max} characters")]
    TextTooLong { field: &'static str, max: usize },
    /// A key path or start directory is longer than [`super::MAX_PATH_CHARS`] characters.
    #[error("the {field} is longer than {max} characters")]
    PathTooLong { field: &'static str, max: usize },
    /// The change would point a connection that holds a secret, or a jump host in front of one, at
    /// another host, port, kind or user, or give one behind a proxy another way
    /// ([`super::EndpointRule::KeepWhileSecretsHeld`]); only the person in the window
    /// does that. The same code as the engine's own refusal.
    #[error(
        "connection {id} holds a secret, leads to a connection that does or goes through a proxy; \
         only the person in rCommander's window changes where it connects and the way there"
    )]
    EndpointChangeNeedsGui { id: ConnectionId },
    /// The jump host would be the connection itself, or one whose chain leads back to it
    /// (RC-110-03).
    #[error("a connection cannot reach itself through its jump hosts")]
    JumpCycle,
    /// The chain of jump hosts would be longer than [`super::MAX_JUMPS`], for this connection or
    /// one that connects through it.
    #[error("a chain of jump hosts is at most {max} hops long")]
    JumpChainTooLong { max: usize },
    /// A jump host that is not an SSH connection, a connection of another kind naming one, or a
    /// jump host that would become one of another kind.
    #[error("only SSH connections use or are jump hosts")]
    JumpNeedsSsh,
    /// The connection is the jump host of others; it is deleted after them or once they name
    /// another one.
    #[error("the connection is the jump host of {}; change those first", .users.join(", "))]
    ConnectionIsJumpHost {
        id: ConnectionId,
        users: Vec<String>,
    },
    /// No proxy has this id (RC-130-76).
    #[error("there is no proxy with id {id}")]
    ProxyNotFound { id: ProxyId },
    /// Connections use the proxy; it is deleted once they name another one or none.
    #[error("the proxy is used by {}; change those first", .users.join(", "))]
    ProxyInUse { id: ProxyId, users: Vec<String> },
    /// A connection would name a jump host and a proxy: the way to the first server of a chain
    /// belongs to that server's connection.
    #[error("a connection with a jump host has no proxy of its own; set it at the first jump host")]
    ProxyWithJump,
    /// A connection of another kind would name a proxy, or one with a proxy become one.
    #[error("only SSH connections go through a proxy")]
    ProxyNeedsSsh,
    /// A password for a proxy without a user name.
    #[error("a proxy password needs a user name")]
    ProxyUserEmpty,
    /// A user name or password that the kind of proxy has no way to send.
    #[error("the login of the proxy is refused: {reason}")]
    ProxyLoginInvalid { reason: &'static str },
    /// No port forward has this id.
    #[error("there is no port forward with id {id}")]
    ForwardNotFound { id: i64 },
    /// A port forward that cannot be stored: an empty or overlong host, a port outside 1 to
    /// 65535, a forward on a connection that is not SSH.
    #[error("the port forward is refused: {reason}")]
    ForwardInvalid { reason: &'static str },
    /// The connection has [`super::MAX_FORWARDS`] port forwards already.
    #[error("a connection has at most {max} port forwards")]
    ForwardsTooMany { max: usize },
    /// The database failed.
    #[error(transparent)]
    Db(#[from] DbError),
}

impl ConnectionError {
    /// Every code, in declaration order.
    pub const ALL_CODES: &[&str] = &[
        "connection_not_found",
        "folder_not_found",
        "credential_not_found",
        "name_empty",
        "name_taken",
        "host_empty",
        "host_invalid",
        "port_invalid",
        "folder_cycle",
        "folder_too_deep",
        "folder_not_empty",
        "auth_unsupported",
        "username_empty",
        "view_unsupported",
        "control_character",
        "text_too_long",
        "path_too_long",
        "endpoint_change_needs_gui",
        "jump_cycle",
        "jump_chain_too_long",
        "jump_needs_ssh",
        "connection_is_jump_host",
        "proxy_not_found",
        "proxy_in_use",
        "proxy_with_jump",
        "proxy_needs_ssh",
        "proxy_user_empty",
        "proxy_login_invalid",
        "forward_not_found",
        "forward_invalid",
        "forwards_too_many",
        "database_error",
    ];

    /// The stable code.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::ConnectionNotFound { .. } => "connection_not_found",
            Self::FolderNotFound { .. } => "folder_not_found",
            Self::CredentialNotFound { .. } => "credential_not_found",
            Self::NameEmpty => "name_empty",
            Self::NameTaken { .. } => "name_taken",
            Self::HostEmpty => "host_empty",
            Self::HostInvalid => "host_invalid",
            Self::PortInvalid { .. } => "port_invalid",
            Self::FolderCycle => "folder_cycle",
            Self::FolderTooDeep { .. } => "folder_too_deep",
            Self::FolderNotEmpty { .. } => "folder_not_empty",
            Self::AuthUnsupported { .. } => "auth_unsupported",
            Self::UsernameEmpty => "username_empty",
            Self::ViewUnsupported { .. } => "view_unsupported",
            Self::ControlCharacter { .. } => "control_character",
            Self::TextTooLong { .. } => "text_too_long",
            Self::PathTooLong { .. } => "path_too_long",
            Self::EndpointChangeNeedsGui { .. } => "endpoint_change_needs_gui",
            Self::JumpCycle => "jump_cycle",
            Self::JumpChainTooLong { .. } => "jump_chain_too_long",
            Self::JumpNeedsSsh => "jump_needs_ssh",
            Self::ConnectionIsJumpHost { .. } => "connection_is_jump_host",
            Self::ProxyNotFound { .. } => "proxy_not_found",
            Self::ProxyInUse { .. } => "proxy_in_use",
            Self::ProxyWithJump => "proxy_with_jump",
            Self::ProxyNeedsSsh => "proxy_needs_ssh",
            Self::ProxyUserEmpty => "proxy_user_empty",
            Self::ProxyLoginInvalid { .. } => "proxy_login_invalid",
            Self::ForwardNotFound { .. } => "forward_not_found",
            Self::ForwardInvalid { .. } => "forward_invalid",
            Self::ForwardsTooMany { .. } => "forwards_too_many",
            Self::Db(_) => "database_error",
        }
    }
}

impl From<sqlx::Error> for ConnectionError {
    fn from(error: sqlx::Error) -> Self {
        Self::Db(DbError::Sqlx(error))
    }
}
