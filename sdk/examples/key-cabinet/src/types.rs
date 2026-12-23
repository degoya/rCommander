//! The secrets world's shapes this plugin uses, mirrored from the contract
//! (`rcommander.wit`), so the logic in `lib.rs` is plain Rust that `cargo test` runs without a
//! WebAssembly toolchain. `guest.rs` maps each to its WIT twin and nothing more.

use std::fmt;

/// `source-state`, the cases a cabinet has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceState {
    Ready,
    Locked,
    Unreachable,
}

/// `secret-field`: which secret of an entry is asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SecretField {
    Password,
    PrivateKey,
    Passphrase,
    Totp,
}

impl SecretField {
    /// The name the WIT enum uses, which is the cabinet's too.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Password => "password",
            Self::PrivateKey => "private-key",
            Self::Passphrase => "passphrase",
            Self::Totp => "totp",
        }
    }
}

/// `secret-entry`: what the person picks an entry by, never a value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SecretEntry {
    pub id: String,
    pub title: String,
    pub user: Option<String>,
    pub url: Option<String>,
}

/// `lease-target`: the server a lent secret is for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeaseTarget {
    pub host: String,
    pub address: Option<String>,
    pub port: u16,
    pub user: Option<String>,
}

/// `grant`: a secret lent for one session.
#[derive(Clone, PartialEq, Eq)]
pub struct Grant {
    /// The cabinet's own id of the loan; rCommander hands it back to `checkin`.
    pub id: String,
    pub value: String,
    /// The account the secret is for, when it is another than the connection's.
    pub user: Option<String>,
    /// When the loan ends by itself, in Unix seconds.
    pub expires: Option<u64>,
}

/// Written by hand, so that no log line and no failed assertion ever shows the value.
impl fmt::Debug for Grant {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Grant")
            .field("id", &self.id)
            .field("value", &"[redacted]")
            .field("user", &self.user)
            .field("expires", &self.expires)
            .finish()
    }
}

/// `failure-kind`, the cases this source answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FailureKind {
    NotFound,
    AccessDenied,
    BadData,
    Io,
}

/// `failure`: a kind and an optional code. It has no parameters here: rCommander keeps none of a
/// call that handles a secret, since one could carry it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Failure {
    pub kind: FailureKind,
    pub code: Option<&'static str>,
}

impl Failure {
    /// A failure of `kind` rCommander has words for itself.
    #[must_use]
    pub fn of(kind: FailureKind) -> Self {
        Self { kind, code: None }
    }

    /// A failure with a code.
    #[must_use]
    pub fn coded(kind: FailureKind, code: &'static str) -> Self {
        Self {
            kind,
            code: Some(code),
        }
    }
}

/// `http-response`, the parts this source reads.
#[derive(Clone, PartialEq, Eq)]
pub struct HttpResponse {
    pub status: u16,
    pub body: Vec<u8>,
}

/// The `http` interface: one request to the granted port. A redirect is answered, never followed;
/// a refused or failed request is an `Err`. The component implements it with the host's function,
/// the tests with a socket.
pub trait Http {
    fn send(&mut self, method: &str, url: &str, body: &str) -> Result<HttpResponse, Failure>;
}
