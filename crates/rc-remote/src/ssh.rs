//! SSH sessions on russh (RC-060-01): connect, check the host key, log in, open channels.
//!
//! [`SshSession::connect`] takes the target, the [`SessionOptions`] (timeouts, keepalive, the
//! order of the methods, the agents), a [`HostKeyGate`] and a [`Credentials`] source. Neither
//! decision lives here: the gate is the trust store's verdict (the engine files the question for
//! a person, RC-050-07), and the credentials are the vault's (RC-050-03), asked for one at a time
//! when their method's turn comes. Nothing here stores, logs or prints a secret; the log names
//! the method that got in and, for a key, its fingerprint.
//!
//! [`SshSession::connect_via`] sets a session up through another one, a jump host (RC-110-03):
//! a `direct-tcpip` channel carries it, and [`SshSession::open_direct_tcpip`] is also what a local
//! port forward opens per connection. [`SshSession::connect_through`] has a proxy open the TCP
//! connection (RC-130-76): SOCKS5 or HTTP CONNECT, never around it.
//!
//! The session is one TCP connection that carries every channel (SFTP, terminal, command);
//! [`open_pty_shell`] turns a channel into the byte stream a terminal or a login script drives,
//! [`exec_command`] runs one command on a channel and collects its output (RC-060-04).

mod agent_offer;
mod auth;
mod auth_prompts;
mod config;
mod error;
mod exec;
mod handler;
mod login_clock;
mod proxy;
mod session;

use async_trait::async_trait;
use secrecy::SecretString;

pub use config::{
    AuthKind, AuthUsed, DEFAULT_AUTH_TIMEOUT, DEFAULT_CONNECT_TIMEOUT, DEFAULT_HANDSHAKE_TIMEOUT,
    DEFAULT_KEEPALIVE, DEFAULT_MAX_AGENT_KEYS, KEEPALIVE_MAX, MAX_AGENT_KEYS, SessionOptions,
    SshTarget, Stage, default_totp_prompt, format_order, parse_order,
};
pub use error::{
    CONNECTION_LOST, CredentialError, HostKeyRefusal, PROXY_LOGIN_REFUSED, PROXY_LOGIN_REQUIRED,
    PROXY_PROTOCOL, PROXY_REFUSED, PROXY_UNREACHABLE, SSH_AUTH_FAILED, SSH_HOST_KEY_CHECK_FAILED,
    SSH_NO_USERNAME, SSH_PROTOCOL, SSH_TIMEOUT, SSH_UNREACHABLE, SshError,
};
pub use exec::{
    DEFAULT_EXEC_OUTPUT, DEFAULT_EXEC_TIMEOUT, ExecLimits, ExecOutput, MAX_EXEC_OUTPUT,
    MAX_EXEC_TIMEOUT, exec_command,
};
pub use proxy::{Proxy, ProxyFailure, ProxyKind, ProxyLogin};
pub use session::{SshSession, open_pty_shell, start_pty_shell};

use crate::OfferedKey;

/// A session channel: SFTP, a terminal or a command runs on one.
pub type SshChannel = russh::Channel<russh::client::Msg>;

/// A channel with a terminal and a shell as a byte stream (`AsyncRead` + `AsyncWrite`).
pub type PtyStream = russh::ChannelStream<russh::client::Msg>;

/// The decision about the key a server presented, made outside the session. It is made at once,
/// without waiting for a person: the handshake's time runs on.
#[async_trait]
pub trait HostKeyGate: Send + Sync {
    /// `Ok` lets the session go on with `offered` for `host` on `port`.
    ///
    /// # Errors
    ///
    /// Why the key is refused; the session fails with [`SshError::HostKey`].
    async fn check(&self, host: &str, port: u16, offered: OfferedKey)
    -> Result<(), HostKeyRefusal>;

    /// The key types trusted for `host` on `port`, which the key exchange asks the server for
    /// first (RC-080-12); none by default.
    async fn known_types(&self, _host: &str, _port: u16) -> Vec<String> {
        Vec::new()
    }
}

/// The secrets of one connection, asked for one at a time and only when needed. How long an
/// answer takes does not count towards [`SessionOptions::auth_timeout`]: a source may have to ask
/// a person first (RC-130-34).
#[async_trait]
pub trait Credentials: Send + Sync {
    /// The stored password; `None` when none is stored.
    ///
    /// # Errors
    ///
    /// [`CredentialError::Locked`] when one is stored and the vault is locked; a read failure.
    async fn password(&self) -> Result<Option<SecretString>, CredentialError>;

    /// The private key and its passphrase; `None` when there is no key.
    ///
    /// # Errors
    ///
    /// As [`Credentials::password`].
    async fn private_key(&self) -> Result<Option<KeyMaterial>, CredentialError>;

    /// The current one-time code of the connection's stored seed (RC-060-08), made when a
    /// server's question asks for it; `None` when no seed is stored or filling codes in is
    /// switched off - then the question is a person's. None by default.
    ///
    /// # Errors
    ///
    /// As [`Credentials::password`].
    async fn totp_code(&self) -> Result<Option<SecretString>, CredentialError> {
        Ok(None)
    }
}

/// A private key's text and its passphrase, as long as the login needs them, with the OpenSSH
/// user certificate a CA signed for it (RC-060-09) - public, its `-cert.pub` line.
#[derive(Debug)]
pub struct KeyMaterial {
    pub key: SecretString,
    pub passphrase: Option<SecretString>,
    pub certificate: Option<String>,
}
