//! Why an SSH, SFTP or FTP session request was refused: no fitting connection, or a request
//! out of bounds. Split off [`EngineError`](super::EngineError) in RC-110-35; the codes are in
//! `codes.rs`.

/// A session request refused; each variant keeps its own code.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum SessionError {
    /// An SSH command on a connection of another kind.
    #[error("connection {id} is not an SSH connection")]
    ConnectionNotSsh { id: crate::ConnectionId },
    /// An `ssh.exec` request out of bounds: an empty or overlong command, a NUL, a limit.
    #[error("invalid command request: {reason}")]
    ExecInvalid { reason: String },
    /// SSH session settings that cannot be stored.
    #[error("invalid session settings: {reason}")]
    SessionPrefsInvalid { reason: String },
    /// An `ftp://` location names no FTP connection, or a connection that is not one.
    #[error("there is no FTP connection named {connection:?}")]
    FtpConnectionNotFound { connection: String },
    /// An `ftp://` location's name fits FTP connections in several folders.
    #[error("{count} FTP connections are named {connection:?}; rename one to reach it by name")]
    FtpConnectionAmbiguous { connection: String, count: usize },
    /// An `sftp://` location names no SSH connection.
    #[error("there is no SSH connection named {connection:?}")]
    SftpConnectionNotFound { connection: String },
    /// An `sftp://` location's name fits SSH connections in several folders.
    #[error("{count} SSH connections are named {connection:?}; rename one to reach it by name")]
    SftpConnectionAmbiguous { connection: String, count: usize },
    /// Nobody allowed this server's files as root; an MCP call cannot (RC-120-78).
    #[error(
        "files as root are not switched on for this connection; only a person can, in the window"
    )]
    RootFilesOff,
    /// An MCP call reached a server's files as root before a person was asked (RC-120-78).
    #[error(
        "files as root need a person's yes: rCommander asks for it when the tool is called directly"
    )]
    RootFilesAsk,
    /// The panel shows no SSH server's files.
    #[error("the panel shows no SSH server")]
    RootFilesNoServer,
    /// The path given for the server's `sftp-server` is none.
    #[error("the path of the server's sftp-server is not an absolute path of plain letters")]
    RootServerPathInvalid,
    /// The proxy a connection goes through has a user name and no stored password (RC-130-76).
    #[error("no password is stored for the proxy {proxy:?}; the person stores it in rCommander")]
    ProxyPasswordMissing { proxy: String },
    /// The connection's sign-in is not its own to change (RC-130-82).
    #[error(
        "key sign-in is set up only for an SSH connection with its own stored password or key, not one with a shared credential, an agent, a key file, a certificate or a secret source"
    )]
    KeySetupNotPossible,
    /// The connection or the question is not what the person was shown (RC-130-82).
    #[error("the connection changed after the question; start again")]
    KeySetupStale,
}
