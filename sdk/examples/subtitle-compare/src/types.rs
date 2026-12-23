//! The compare world's shapes this plugin uses, mirrored from the contract
//! (`rcommander.wit`), so the logic in `lib.rs` is plain Rust that `cargo test` runs without a
//! WebAssembly toolchain. `guest.rs` maps each to its WIT twin and nothing more.

/// `change-kind`: what became of one subtitle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChangeKind {
    Added,
    Removed,
    Changed,
    Moved,
}

/// `change`: one change from the old file to the new one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub kind: ChangeKind,
    /// Where: here the time a subtitle starts at.
    pub path: String,
    /// Which part of the subtitle changed.
    pub column: Option<String>,
    pub old_value: Option<String>,
    pub new_value: Option<String>,
    /// The lines the value is on, from 1: where rCommander's text view jumps to.
    pub old_line: Option<u32>,
    pub new_line: Option<u32>,
}

/// `notice`: something the person should know, as a code of `locales/` and the values of its text's
/// `{name}`s.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    pub code: &'static str,
    pub params: Vec<(String, String)>,
}

/// `compare-summary`: how many changes there are of each kind, listed or not.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    pub added: u32,
    pub removed: u32,
    pub changed: u32,
    pub moved: u32,
    /// The list holds only the first changes.
    pub truncated: bool,
}

/// `comparison`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Comparison {
    pub summary: Summary,
    pub changes: Vec<Change>,
    pub notices: Vec<Notice>,
}

/// `failure-kind`, the cases this plugin answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FailureKind {
    BadData,
    Cancelled,
    Io,
}

/// `failure`: a kind and an optional code from `locales/`.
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

    /// `bad-data` with one of the codes in `locales/`.
    #[must_use]
    pub fn bad(code: &'static str) -> Self {
        Self {
            kind: FailureKind::BadData,
            code: Some(code),
        }
    }
}
