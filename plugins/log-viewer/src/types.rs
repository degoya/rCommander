//! The viewer world's shapes, mirrored one to one from `docs/plugins.md` ("The worlds"), so the
//! guest binding (`src/guest.rs`) maps each to its WIT twin without logic of its own. `purpose`
//! and `theme` are not mirrored: the log viewer answers the same for the Lister and Quick View
//! and names token classes, never colours. [`Settings`] are the plugin's own.
//!
//! The shapes every bundled viewer shares are `rc-plugin-kit`'s (RC-120-29), re-exported here. A
//! log uses `invalid` (errors), `function` (warnings), `type-name` (information, stack traces),
//! `comment` (debug), `number` (timestamps), `literal` (addresses, URLs, paths), `key`, `string`
//! and `punctuation`.

use rc_plugin_text::Encoding;

pub use rc_plugin_kit::types::{
    Document, Failure, FailureKind, Output, Sink, Source, Token, TokenClass, TreeNode,
};

/// The plugin's settings, read once when a document opens.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Settings {
    pub encoding: EncodingSetting,
    pub level_colour: LevelColour,
}

/// The setting `encoding`: how the file's bytes are read. The text `text` writes is UTF-8
/// whatever the file's encoding, and token offsets refer to it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EncodingSetting {
    /// A byte-order mark (UTF-8, UTF-16), else UTF-8 when the whole file is valid UTF-8, else
    /// Windows-1252, the ANSI code page logs of Western European Windows are written in.
    #[default]
    Auto,
    Fixed(Encoding),
}

impl EncodingSetting {
    /// The setting's value; anything that names no encoding is the default, `auto`.
    #[must_use]
    pub fn from_setting(value: Option<&str>) -> Self {
        value
            .and_then(|value| value.parse().ok())
            .map_or(Self::Auto, Self::Fixed)
    }
}

/// The setting `level_colour`: what a level colours.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LevelColour {
    /// The level word alone; the rest of the line is coloured by its parts.
    #[default]
    Word,
    /// The whole line of an error or a warning, and the stack trace after it, in the level's
    /// colour; other lines as with `Word`.
    Line,
}

impl LevelColour {
    /// The setting's value; anything the manifest does not offer is the default, `word`.
    #[must_use]
    pub fn from_setting(value: Option<&str>) -> Self {
        match value {
            Some("line") => Self::Line,
            _ => Self::Word,
        }
    }
}
