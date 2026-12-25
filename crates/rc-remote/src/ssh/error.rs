//! Why a session did not come up or went away, each with a stable code.
//!
//! The transport's own error text is not carried into a message: a server's disconnect reason
//! is free text from the other side. No variant holds a secret; a host key is public.

use crate::{
    CertificateError, HOST_KEY_CHANGED, HOST_KEY_REVOKED, HOST_KEY_UNKNOWN, KeyError, OfferedKey,
    PrivateKeyError,
    certificate::{
        SSH_CERTIFICATE_EXPIRED, SSH_CERTIFICATE_INVALID, SSH_CERTIFICATE_KEY_MISMATCH,
        SSH_CERTIFICATE_NOT_YET_VALID, SSH_CERTIFICATE_PRINCIPAL,
    },
    ssh::{AuthKind, ProxyFailure, Stage},
};

/// No user name is set for the connection.
pub const SSH_NO_USERNAME: &str = "ssh_no_username";
/// The server cannot be reached: name resolution, a refused or unreachable TCP connect.
pub const SSH_UNREACHABLE: &str = "ssh_unreachable";
/// A step of the setup took longer than its timeout.
pub const SSH_TIMEOUT: &str = "ssh_timeout";
/// The host-key check itself failed (the trust store could not be read).
pub const SSH_HOST_KEY_CHECK_FAILED: &str = "ssh_host_key_check_failed";
/// No method in the connection's order signed the login in.
pub const SSH_AUTH_FAILED: &str = "ssh_auth_failed";
/// The session went away: the server closed it, or keepalives stayed unanswered.
pub const CONNECTION_LOST: &str = "connection_lost";
/// The server broke the protocol or refused a request.
pub const SSH_PROTOCOL: &str = "ssh_protocol";
/// The proxy cannot be reached, or did not answer in time (RC-130-76).
pub const PROXY_UNREACHABLE: &str = "proxy_unreachable";
/// The proxy wants a login and none is set.
pub const PROXY_LOGIN_REQUIRED: &str = "proxy_login_required";
/// The proxy did not accept the login.
pub const PROXY_LOGIN_REFUSED: &str = "proxy_login_refused";
/// The proxy answered and does not connect to the server.
pub const PROXY_REFUSED: &str = "proxy_refused";
/// The proxy's answer is not one of its protocol, or the protocol cannot carry the request.
pub const PROXY_PROTOCOL: &str = "proxy_protocol";
/// The setup was cancelled.
pub const CANCELLED: &str = "cancelled";
/// A secret was needed and the vault is locked.
const VAULT_LOCKED: &str = "vault_locked";

/// Why the host-key gate refused a key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HostKeyRefusal {
    /// Nothing is stored for this host and key type: a person has to decide.
    Unknown,
    /// Another key of this type is stored: a hard stop.
    Changed { stored_fingerprint: String },
    /// The key is revoked (`@revoked` in an imported `known_hosts`): a hard stop, no question.
    Revoked,
    /// The check could not be made.
    Failed { reason: String },
}

/// Why a secret could not be had for the login.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CredentialError {
    /// A secret is stored and the vault is locked; only a person can unlock it.
    #[error("a stored secret is needed and the vault is locked")]
    Locked,
    /// Reading it failed; `code` is the source's stable code.
    #[error("{message}")]
    Failed { code: &'static str, message: String },
}

/// Why an SSH session failed.
#[derive(Debug, thiserror::Error)]
pub enum SshError {
    #[error("the connection names no user to log in as")]
    NoUsername,
    #[error("cannot reach the SSH server {host}:{port}: {reason}")]
    Unreachable {
        host: String,
        port: u16,
        reason: String,
    },
    #[error("the SSH server did not complete the {stage} within {seconds} s")]
    Timeout { stage: Stage, seconds: u64 },
    #[error("cancelled")]
    Cancelled,
    #[error("the SSH server {host}:{port} presented a key ({}) that is not trusted", .offered.fingerprint)]
    HostKey {
        host: String,
        port: u16,
        offered: Box<OfferedKey>,
        refusal: HostKeyRefusal,
    },
    #[error(transparent)]
    HostKeyUnreadable(#[from] KeyError),
    #[error(transparent)]
    Credential(#[from] CredentialError),
    #[error(transparent)]
    Key(#[from] PrivateKeyError),
    /// The key's certificate was not sent or was refused, for a reason it tells (RC-060-09).
    #[error(transparent)]
    Certificate(#[from] CertificateError),
    #[error("the SSH server accepted none of the methods tried ({})", list(.tried))]
    AuthFailed { tried: Vec<AuthKind> },
    #[error("the SSH connection was lost")]
    ConnectionLost,
    #[error("the SSH connection failed: {reason}")]
    Protocol { reason: String },
    /// The proxy, `host:port`, did not open the way (RC-130-76).
    #[error("the proxy {proxy} {failure}")]
    Proxy {
        proxy: String,
        failure: ProxyFailure,
    },
}

impl SshError {
    /// Every code of the session's own failures, in declaration order; a credential source's
    /// failure keeps the code of its source, a host key that does not parse one of
    /// [`KeyError::ALL_CODES`].
    pub const ALL_CODES: &[&str] = &[
        SSH_NO_USERNAME,
        SSH_UNREACHABLE,
        SSH_TIMEOUT,
        CANCELLED,
        HOST_KEY_UNKNOWN,
        HOST_KEY_CHANGED,
        HOST_KEY_REVOKED,
        SSH_HOST_KEY_CHECK_FAILED,
        VAULT_LOCKED,
        "key_format_unknown",
        "key_passphrase_needed",
        "key_passphrase_wrong",
        SSH_CERTIFICATE_INVALID,
        SSH_CERTIFICATE_KEY_MISMATCH,
        SSH_CERTIFICATE_EXPIRED,
        SSH_CERTIFICATE_NOT_YET_VALID,
        SSH_CERTIFICATE_PRINCIPAL,
        SSH_AUTH_FAILED,
        CONNECTION_LOST,
        SSH_PROTOCOL,
        PROXY_UNREACHABLE,
        PROXY_LOGIN_REQUIRED,
        PROXY_LOGIN_REFUSED,
        PROXY_REFUSED,
        PROXY_PROTOCOL,
    ];

    /// The stable code.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::NoUsername => SSH_NO_USERNAME,
            Self::Unreachable { .. } => SSH_UNREACHABLE,
            Self::Timeout { .. } => SSH_TIMEOUT,
            Self::Cancelled => CANCELLED,
            Self::HostKey { refusal, .. } => match refusal {
                HostKeyRefusal::Unknown => HOST_KEY_UNKNOWN,
                HostKeyRefusal::Changed { .. } => HOST_KEY_CHANGED,
                HostKeyRefusal::Revoked => HOST_KEY_REVOKED,
                HostKeyRefusal::Failed { .. } => SSH_HOST_KEY_CHECK_FAILED,
            },
            Self::HostKeyUnreadable(error) => error.code(),
            Self::Credential(CredentialError::Locked) => VAULT_LOCKED,
            Self::Credential(CredentialError::Failed { code, .. }) => code,
            Self::Key(error) => match error {
                PrivateKeyError::Unknown => "key_format_unknown",
                PrivateKeyError::PassphraseNeeded => "key_passphrase_needed",
                PrivateKeyError::PassphraseWrong => "key_passphrase_wrong",
            },
            Self::Certificate(error) => error.code(),
            Self::AuthFailed { .. } => SSH_AUTH_FAILED,
            Self::ConnectionLost => CONNECTION_LOST,
            Self::Protocol { .. } => SSH_PROTOCOL,
            Self::Proxy { failure, .. } => match failure {
                ProxyFailure::Unreachable { .. } => PROXY_UNREACHABLE,
                ProxyFailure::LoginRequired => PROXY_LOGIN_REQUIRED,
                ProxyFailure::LoginRefused => PROXY_LOGIN_REFUSED,
                ProxyFailure::Refused { .. } => PROXY_REFUSED,
                ProxyFailure::Protocol { .. } => PROXY_PROTOCOL,
            },
        }
    }

    /// A transport failure of russh, without the other side's free text.
    pub(crate) fn transport(error: &russh::Error) -> Self {
        match error {
            russh::Error::Disconnect
            | russh::Error::HUP
            | russh::Error::SendError
            | russh::Error::KeepaliveTimeout
            | russh::Error::InactivityTimeout => Self::ConnectionLost,
            russh::Error::IO(io) => Self::Protocol {
                reason: io.kind().to_string(),
            },
            other => Self::Protocol {
                reason: protocol_reason(other),
            },
        }
    }
}

/// A short, fixed description of a protocol failure.
fn protocol_reason(error: &russh::Error) -> String {
    match error {
        russh::Error::NoCommonAlgo { kind, .. } => format!("no common {kind:?} algorithm"),
        russh::Error::Version => "not an SSH server".to_owned(),
        russh::Error::ChannelOpenFailure(reason) => format!("channel refused ({reason:?})"),
        russh::Error::RequestDenied => "the server refused the request".to_owned(),
        _ => "protocol error".to_owned(),
    }
}

fn list(tried: &[AuthKind]) -> String {
    if tried.is_empty() {
        return "no method had what it needs".to_owned();
    }
    tried
        .iter()
        .map(|kind| kind.as_str())
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
#[path = "error_tests.rs"]
mod tests;
