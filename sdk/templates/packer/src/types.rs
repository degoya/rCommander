//! The packer world's shapes this plugin uses, mirrored from `wit/rcommander.wit`, so the logic
//! in `lib.rs` is plain Rust that `cargo test` runs without a WebAssembly toolchain.
//! `src/guest.rs` maps each to its WIT twin and nothing more.

/// One member of the archive, as `list` answers it and `extract` reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Member {
    pub name: String,
    /// Where its contents start in the archive file.
    pub offset: u64,
    pub size: u64,
    /// Seconds since 1970, when the header states them.
    pub modified: Option<u64>,
}

/// `failure-kind`, the cases this plugin answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FailureKind {
    NotSupported,
    BadData,
    Cancelled,
    Io,
}

/// `failure`: a kind and an optional code from `locales/en.json`, which starts with the plugin's
/// id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    pub kind: FailureKind,
    pub code: Option<String>,
    /// The values of the text's placeholders: `{name}` is filled from `("name", ...)`.
    pub params: Vec<(String, String)>,
}

impl Failure {
    /// A failure of `kind` without a code of its own.
    #[must_use]
    pub fn of(kind: FailureKind) -> Self {
        Self {
            kind,
            code: None,
            params: Vec::new(),
        }
    }

    /// `bad-data` with one of the codes in `locales/en.json`.
    #[must_use]
    pub fn bad(code: &str) -> Self {
        Self {
            kind: FailureKind::BadData,
            code: Some(code.to_owned()),
            params: Vec::new(),
        }
    }

    /// The failure with the value of one placeholder of its text.
    #[must_use]
    pub fn with(mut self, placeholder: &str, value: &str) -> Self {
        self.params.push((placeholder.to_owned(), value.to_owned()));
        self
    }
}

/// The `source` interface over one handle: the archive, or a file to pack, read in windows.
pub trait Source {
    /// `info(src).size`.
    fn size(&self) -> u64;
    /// `read-at`: at most `length` bytes (at most 1 MiB) from `offset`; fewer only at the end.
    fn read_at(&mut self, offset: u64, length: u32) -> Result<Vec<u8>, Failure>;
    /// `should-stop`: the person moved on; the running call ends with `cancelled`.
    fn should_stop(&mut self) -> bool;
}

/// The `sink` interface over one handle: an entry being extracted, or the archive being written.
pub trait Sink {
    /// `write-at`: at most 1 MiB at `offset`.
    fn write_at(&mut self, offset: u64, bytes: &[u8]) -> Result<(), Failure>;
}
