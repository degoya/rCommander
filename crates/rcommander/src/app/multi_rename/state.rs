//! Where the dialog stands: the preset chosen, the preview, the status line.

use std::fmt;

use super::{Field, PreviewError};
use crate::i18n::t;

/// A choice of the presets' drop-down.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PresetChoice {
    /// Total Commander's `<Default>`: every field reset.
    Default,
    /// The rule of the last run.
    Last,
    Named(String),
}

impl fmt::Display for PresetChoice {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Default => formatter.write_str(t!("multi_rename.preset_default")),
            Self::Last => formatter.write_str(t!("multi_rename.preset_last")),
            Self::Named(name) => formatter.write_str(name),
        }
    }
}

/// Where the preview stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Preview {
    /// Asked for, not answered yet.
    Pending,
    Ready {
        changes: usize,
        conflicts: usize,
    },
    /// The values of plugin fields are being read: this many entries still wait for theirs, the
    /// others show their new names.
    Reading {
        left: usize,
    },
    /// The rule does not work: a mask, a regular expression, a missing entry.
    Failed(PreviewError),
    /// A counter field is no number.
    Invalid(Field),
}

/// The status line: what the dialog last did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    None,
    Busy,
    Info(String),
    Error(String),
}
