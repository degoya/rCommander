//! The packer world's shapes this plugin uses, mirrored from the contract, so the logic is plain
//! Rust that `cargo test` runs without a WebAssembly toolchain. `guest.rs` maps each to its twin
//! in the contract and nothing more.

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
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Failure {
    pub kind: FailureKind,
    pub code: Option<&'static str>,
}

impl Failure {
    /// A failure of `kind` without a code of its own.
    #[must_use]
    pub const fn of(kind: FailureKind) -> Self {
        Self { kind, code: None }
    }

    /// `bad-data` with one of the codes in `locales/en.json`.
    #[must_use]
    pub const fn bad(code: &'static str) -> Self {
        Self {
            kind: FailureKind::BadData,
            code: Some(code),
        }
    }

    /// `not-supported` with one of the codes in `locales/en.json`.
    #[must_use]
    pub const fn refused(code: &'static str) -> Self {
        Self {
            kind: FailureKind::NotSupported,
            code: Some(code),
        }
    }
}

/// The `source` interface over one handle: an archive, or a file to pack, read in windows.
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
