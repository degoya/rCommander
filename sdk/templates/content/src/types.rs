//! The content world's shapes this plugin uses, mirrored from `wit/rcommander.wit`, so the logic
//! in `lib.rs` is plain Rust that `cargo test` runs without a WebAssembly toolchain.
//! `src/guest.rs` maps each to its WIT twin and nothing more.

/// `field-type`, the types this plugin has; the contract also knows `float`, `date`, `time`,
/// `datetime` and `boolean`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldType {
    Integer,
    Choice,
    Text,
}

/// `field`: one value the plugin reads from a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Field {
    /// The key, `a-z0-9_`; its text is `<id>.field.<name>` of `locales/en.json`.
    pub name: &'static str,
    pub field_type: FieldType,
    /// The keys of the units a person picks from; empty for a field without. Their texts are
    /// `<id>.unit.<name>`, and `get` is told the unit by its place here.
    pub units: &'static [&'static str],
    /// The keys of a `Choice`'s values, in the order they sort.
    pub choices: &'static [&'static str],
    /// Whether the first click on the column header sorts largest first.
    pub descending: bool,
}

/// `value`, of the type its field names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    Integer(i64),
    /// An index into the field's `choices`.
    Choice(u32),
    Text(String),
}

/// `answer`: what became of one wanted value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    Value(Value),
    /// The file has no such value.
    Empty,
    /// Slow: rCommander asks again with slow values allowed.
    Delayed,
    Failed(Failure),
}

/// `failure-kind`, the cases this plugin answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FailureKind {
    NotFound,
    NotSupported,
    Cancelled,
    Io,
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
}

/// `interface source`: the file of this call.
pub trait Source {
    /// `info(src).size`.
    fn size(&self) -> u64;
    /// `read-at`: at most `length` bytes (at most 1 MiB) from `offset`; fewer only at the end.
    fn read_at(&mut self, offset: u64, length: u32) -> Result<Vec<u8>, Failure>;
    /// `should-stop`: the person moved on; the running call ends with `cancelled`.
    fn should_stop(&mut self) -> bool;
}
