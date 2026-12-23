//! The shapes of the connection world this plugin uses, written from the contract
//! (`crates/rc-plugin-api/wit/rcommander.wit`), so the logic is plain Rust that `cargo test` runs
//! without a WebAssembly toolchain. `src/guest.rs` maps each to its WIT twin and nothing more.
//!
//! What the plugin has no use for is not here: it asks no questions, has no settings, and never
//! takes a file's bytes into its own memory.

use std::collections::BTreeMap;

/// The handle of a file to write, for one call.
pub type Source = u32;
/// The handle that takes the bytes of a `read`, for one call.
pub type Sink = u32;

/// rCommander refuses a page with more entries.
pub const MAX_ENTRIES: usize = 4096;
/// rCommander refuses a longer cursor.
pub const MAX_CURSOR_BYTES: usize = 1024;
/// The longest body of one `send`.
pub const MAX_SEND_BYTES: u64 = 64 << 20;

/// `failure-kind`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FailureKind {
    NotFound,
    Exists,
    AccessDenied,
    NotSupported,
    BadData,
    WrongPassword,
    Cancelled,
    Io,
    Other,
}

/// `failure`: a kind, and a code with what its text has placeholders for - this plugin's
/// (`errors.rs`) or the host's own, handed on as it came.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    pub kind: FailureKind,
    pub code: Option<String>,
    pub params: BTreeMap<String, String>,
}

impl Failure {
    /// A failure that its kind says enough about.
    #[must_use]
    pub fn of(kind: FailureKind) -> Self {
        Self {
            kind,
            code: None,
            params: BTreeMap::new(),
        }
    }

    #[must_use]
    pub fn coded(kind: FailureKind, code: &str) -> Self {
        Self {
            code: Some(code.to_owned()),
            ..Self::of(kind)
        }
    }

    /// The same failure, with `value` for the placeholder `name` of its text.
    #[must_use]
    pub fn with(mut self, name: &str, value: impl Into<String>) -> Self {
        self.params.insert(name.to_owned(), value.into());
        self
    }

    #[must_use]
    pub fn code(&self) -> Option<&str> {
        self.code.as_deref()
    }
}

/// `entry-kind`. This plugin never answers a link: object storage has none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryKind {
    File,
    Folder,
}

/// `entry`, without the attributes, which object storage has none of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub kind: EntryKind,
    pub size: Option<u64>,
    /// `2025-11-19T10:00:00+00:00`.
    pub modified: Option<String>,
}

/// `listing`: one page of a folder, and the cursor of the next.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Listing {
    pub entries: Vec<Entry>,
    pub next: Option<String>,
}

/// `write-mode`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WriteMode {
    CreateNew,
    Truncate,
    Append,
}

/// `http-response`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HttpResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

/// What the plugin asks of rCommander, from the interfaces `host`, `source`, `sink`, `connection`,
/// `http` and `http-streams`. An address is relative to the one the person entered; a redirect is
/// answered, not followed.
pub trait Host {
    /// `host.log`.
    fn log(&mut self, level: &str, message: &str);
    /// The size `source.info` states.
    fn source_size(&mut self, src: Source) -> u64;
    /// `source.should-stop`.
    fn should_stop(&mut self) -> bool;
    /// `connection.field`: what the form holds; never a secret.
    fn field(&mut self, name: &str) -> Option<String>;
    /// `http.request`, for small bodies; the one request that still goes out after a stop.
    fn http(
        &mut self,
        method: &str,
        url: &str,
        headers: &[(String, String)],
        body: &[u8],
    ) -> Result<HttpResponse, Failure>;
    /// `http-streams.send`: `length` bytes of `body` from `offset`.
    fn send(
        &mut self,
        method: &str,
        url: &str,
        headers: &[(String, String)],
        body: Source,
        offset: u64,
        length: u64,
    ) -> Result<HttpResponse, Failure>;
    /// `http-streams.receive`: the body of a good answer goes into `out`; more than `length` bytes
    /// of it are an error.
    fn receive(
        &mut self,
        url: &str,
        headers: &[(String, String)],
        out: Sink,
        length: u64,
    ) -> Result<HttpResponse, Failure>;
    /// `sink.committed`: how many bytes `out` holds.
    fn committed(&mut self, out: Sink) -> u64;
}
