//! The connection world's shapes this plugin uses, mirrored from `wit/rcommander.wit`, so the
//! logic in `lib.rs` is plain Rust that `cargo test` runs without a WebAssembly toolchain.
//! `src/guest.rs` maps each to its WIT twin and nothing more.

/// `entry`: one file or folder. The host drops a name that is no single name of a path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub folder: bool,
    /// Bytes of a file; `None` when the server does not say.
    pub size: Option<u64>,
    /// RFC 3339 in UTC with a numeric offset: `2025-11-19T10:00:00+00:00`.
    pub modified: Option<String>,
}

/// `failure-kind`, the cases this plugin answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FailureKind {
    NotFound,
    Exists,
    AccessDenied,
    NotSupported,
    BadData,
    Cancelled,
    Io,
}

/// `failure`: a kind and an optional code from `locales/en.json`, which starts with the plugin's
/// id. A failure of the host has a code of the host's: hand it on as it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    pub kind: FailureKind,
    pub code: Option<String>,
}

impl Failure {
    /// A failure of `kind` without a code of its own.
    #[must_use]
    pub fn of(kind: FailureKind) -> Self {
        Self { kind, code: None }
    }

    /// A failure of `kind` with one of the codes in `locales/en.json`.
    #[must_use]
    pub fn coded(kind: FailureKind, code: &str) -> Self {
        Self {
            kind,
            code: Some(code.to_owned()),
        }
    }
}

/// `http-response`, the parts this plugin reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HttpResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

/// What the calls ask of rCommander: the form's fields and requests to the address the person
/// entered. A relative `path` is resolved against it; a redirect is answered, never followed; a
/// refused or failed request is an `Err`.
pub trait Host {
    /// `connection.field`: what the person entered; a secret slot is never answered.
    fn field(&mut self, name: &str) -> Option<String>;
    /// `http.request` without a body: an answer of at most a few MiB, held in memory. `method` is
    /// one of `GET`, `HEAD`, `POST`, `PUT`, `PATCH` and `DELETE`.
    fn request(
        &mut self,
        method: &str,
        path: &str,
        headers: &[(String, String)],
    ) -> Result<HttpResponse, Failure>;
    /// `http-streams.receive`: a file's bytes straight into the sink of the call, from its start;
    /// more than `length` of them is an `Err`. The body of a good answer is empty here.
    fn receive(
        &mut self,
        path: &str,
        headers: &[(String, String)],
        length: u64,
    ) -> Result<HttpResponse, Failure>;
    /// `source.info`: the size of the file a `write` was handed.
    fn size(&mut self) -> u64;
    /// `http-streams.send` with `PUT`: the first `length` bytes of that file straight to the
    /// server, at most [`crate::MAX_SEND`].
    fn put(
        &mut self,
        path: &str,
        headers: &[(String, String)],
        length: u64,
    ) -> Result<HttpResponse, Failure>;
    /// `source.should-stop`: the person stopped the copy; the call ends with `cancelled`.
    fn should_stop(&mut self) -> bool;
}
