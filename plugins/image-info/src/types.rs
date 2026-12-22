//! The content world's shapes this plugin uses, mirrored from the contract, so the logic is plain
//! Rust that `cargo test` runs natively and `src/guest.rs` maps each to its WIT twin. The
//! `source` interface and the failure are `rc-plugin-kit`'s, as in every bundled plugin.

pub use rc_plugin_kit::types::{Failure, FailureKind, Source};

/// `field-type`, the types this plugin has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldType {
    Integer,
    Float,
}

/// `field`: one value read from a file. None here has units or choices, and all sort largest
/// first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Field {
    /// The key; its title is `<id>.field.<name>` of the locales.
    pub name: &'static str,
    pub field_type: FieldType,
}

/// `value`, of the type its field names.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Value {
    Integer(i64),
    Float(f64),
}

/// `answer`. A header is read at once, so nothing is ever `delayed`.
#[derive(Clone, Debug, PartialEq)]
pub enum Answer {
    Value(Value),
    /// The file has no such value.
    Empty,
    Failed(Failure),
}
