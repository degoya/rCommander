//! The viewer world's shapes, mirrored one to one from `docs/plugins.md` ("The worlds"), so the
//! guest binding (`src/guest.rs`) maps each to its WIT twin without logic of its own, as the JSON
//! viewer's does. `purpose` and `theme` are not mirrored: the XML viewer answers the same for the
//! Lister and Quick View and names token classes, never colours.
//!
//! The shapes every bundled viewer shares are `rc-plugin-kit`'s (RC-120-29), re-exported here. XML
//! uses `type-name` (element names), `key` (attribute names), `string` (attribute values, CDATA),
//! `comment`, `keyword` (`<?...?>`, `<!DOCTYPE ...>`), `literal` (entities), `punctuation` and
//! `invalid`.

pub use rc_plugin_kit::types::{
    Document, Failure, FailureKind, Output, Sink, Source, Token, TokenClass, TreeNode,
};

/// The setting `format` (`manifest.toml`, `[[settings]]`): the text as the file has it, or
/// indented an element a line, since a minified file is otherwise one line.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Format {
    #[default]
    AsIs,
    Pretty,
}

impl Format {
    /// The setting's value; anything but `pretty` is the default, `as_is`.
    #[must_use]
    pub fn from_setting(value: Option<&str>) -> Self {
        match value {
            Some("pretty") => Self::Pretty,
            _ => Self::AsIs,
        }
    }
}
