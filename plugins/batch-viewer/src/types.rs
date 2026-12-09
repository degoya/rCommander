//! The viewer world's shapes, mirrored one to one from `docs/plugins.md` ("The worlds"), so the
//! guest binding (`src/guest.rs`) maps each to its WIT twin without logic of its own. `purpose`
//! and `theme` are not mirrored: the batch viewer answers the same for the Lister and Quick View
//! and names token classes, never colours. [`Encoding`] is the plugin's own setting.
//!
//! The shapes every bundled viewer shares are `rc-plugin-kit`'s (RC-120-29), re-exported here. A
//! batch file uses `keyword`, `key` (variables), `string`, `number`, `comment`, `punctuation`,
//! `operator` and `function` (labels).

pub use rc_plugin_kit::types::{
    Document, Failure, FailureKind, Output, Sink, Source, Token, TokenClass, TreeNode,
};

/// The setting `encoding`: how the file's bytes are read. The text `text` writes is UTF-8
/// whatever the file's encoding, and token offsets refer to it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Encoding {
    /// UTF-8 when the file is valid UTF-8 or starts with a byte-order mark, else cp850: batch
    /// files of German Windows installations are written in the OEM code page.
    #[default]
    Auto,
    Utf8,
    Cp850,
    Cp437,
    Windows1252,
}

impl Encoding {
    /// The setting's value; anything the manifest does not offer is the default, `auto`.
    #[must_use]
    pub fn from_setting(value: Option<&str>) -> Self {
        match value {
            Some("utf-8") => Self::Utf8,
            Some("cp850") => Self::Cp850,
            Some("cp437") => Self::Cp437,
            Some("windows-1252") => Self::Windows1252,
            _ => Self::Auto,
        }
    }

    /// The encoding `rc-plugin-text` decodes; `auto`, resolved by `open` before any decoding,
    /// reads as UTF-8.
    #[must_use]
    pub fn text(self) -> rc_plugin_text::Encoding {
        match self {
            Self::Auto | Self::Utf8 => rc_plugin_text::Encoding::Utf8,
            Self::Cp850 => rc_plugin_text::Encoding::Cp850,
            Self::Cp437 => rc_plugin_text::Encoding::Cp437,
            Self::Windows1252 => rc_plugin_text::Encoding::Windows1252,
        }
    }
}
