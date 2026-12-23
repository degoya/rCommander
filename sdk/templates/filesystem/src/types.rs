//! The file-system world's shapes this plugin uses, mirrored from `wit/rcommander.wit`, so the
//! logic in `lib.rs` is plain Rust that `cargo test` runs without a WebAssembly toolchain.
//! `src/guest.rs` maps each to its WIT twin and nothing more.

/// One entry, as `list` and `stat` answer it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// The last name, without a folder.
    pub name: String,
    pub folder: bool,
    /// The bytes of a file.
    pub size: Option<u64>,
    /// RFC 3339 in UTC with a numeric offset: `2025-11-19T10:00:00+00:00`.
    pub modified: Option<String>,
}

/// `write-mode`: how `write` opens its target.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WriteMode {
    CreateNew,
    Truncate,
    /// Goes on at the file's current length: the source holds what is still missing.
    Append,
}

/// `failure-kind`, the cases this plugin answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FailureKind {
    NotFound,
    Exists,
    NotSupported,
    Cancelled,
    Io,
    Other,
}

/// `failure`: a kind and an optional code from `locales/en.json`, which starts with the plugin's
/// id.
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

/// The `source` interface over one handle: the file to write, read in windows.
pub trait Source {
    /// `info(src).size`.
    fn size(&self) -> u64;
    /// `read-at`: at most `length` bytes (at most 1 MiB) from `offset`; fewer only at the end.
    fn read_at(&mut self, offset: u64, length: u32) -> Result<Vec<u8>, Failure>;
    /// `should-stop`: the person moved on; the running call ends with `cancelled`.
    fn should_stop(&mut self) -> bool;
}

/// The `sink` interface over one handle: where a `read` goes.
pub trait Sink {
    /// `write-at`: at most 1 MiB at `offset`.
    fn write_at(&mut self, offset: u64, bytes: &[u8]) -> Result<(), Failure>;
}

/// The `ask` interface: a question in rCommander's dialog while a call runs.
pub trait Ask {
    /// `ask.confirm`: the question is the text `code` of `locales/en.json`, `params` its
    /// placeholders. False when nobody can answer, as in a call for an MCP client.
    fn confirm(&mut self, code: &str, params: &[(&str, &str)]) -> bool;
}
