//! The viewer world's shapes, mirrored one to one from `docs/plugins.md` ("The worlds"), so the
//! guest binding (`src/guest.rs`) maps each to its WIT twin without logic of its own, and the
//! plugin's three settings. `purpose` and `theme` are not mirrored: the CSV viewer answers the
//! same for the Lister and Quick View and names token classes, never colours.
//!
//! The shapes every bundled viewer shares are `rc-plugin-kit`'s (RC-120-29), re-exported here. CSV
//! gives each column one of eight in turn ([`crate::tokens::COLUMN_CLASSES`]), the separators
//! `punctuation`, a broken field `invalid`.

pub use rc_plugin_kit::types::{
    Document, Failure, FailureKind, Output, Sink, Source, Token, TokenClass, TreeNode,
};

/// The setting `separator` (`manifest.toml`, `[[settings]]`): the byte the person chose, or the
/// file's own (`auto`, [`crate::detect::separator`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SeparatorSetting {
    #[default]
    Auto,
    Fixed(u8),
}

impl SeparatorSetting {
    /// The setting's value; anything unknown is the default, `auto`.
    #[must_use]
    pub fn from_setting(value: Option<&str>) -> Self {
        match value {
            Some("comma") => Self::Fixed(b','),
            Some("semicolon") => Self::Fixed(b';'),
            Some("tab") => Self::Fixed(b'\t'),
            Some("pipe") => Self::Fixed(b'|'),
            _ => Self::Auto,
        }
    }
}

/// The setting `header`: whether the first record names the columns.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HeaderSetting {
    /// When none of the first record's fields is a number ([`crate::detect::is_number`]).
    #[default]
    Auto,
    Yes,
    No,
}

impl HeaderSetting {
    /// The setting's value; anything unknown is the default, `auto`.
    #[must_use]
    pub fn from_setting(value: Option<&str>) -> Self {
        match value {
            Some("yes") => Self::Yes,
            Some("no") => Self::No,
            _ => Self::Auto,
        }
    }
}

/// The setting `encoding`: how the file's bytes are read. The text the host gets is UTF-8 either
/// way, and the tokens count its bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EncodingSetting {
    /// UTF-8 when the whole file is valid UTF-8, else Windows-1252 - Excel writes CSV so on
    /// Windows.
    #[default]
    Auto,
    Utf8,
    Windows1252,
}

impl EncodingSetting {
    /// The setting's value; anything unknown is the default, `auto`.
    #[must_use]
    pub fn from_setting(value: Option<&str>) -> Self {
        match value {
            Some("utf-8") => Self::Utf8,
            Some("windows-1252") => Self::Windows1252,
            _ => Self::Auto,
        }
    }
}

/// The plugin's settings, read once when a document opens.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Settings {
    pub separator: SeparatorSetting,
    pub header: HeaderSetting,
    pub encoding: EncodingSetting,
}

impl Settings {
    /// The three settings from their stored values; a missing or unknown one is `auto`.
    #[must_use]
    pub fn from_values(
        separator: Option<&str>,
        header: Option<&str>,
        encoding: Option<&str>,
    ) -> Self {
        Self {
            separator: SeparatorSetting::from_setting(separator),
            header: HeaderSetting::from_setting(header),
            encoding: EncodingSetting::from_setting(encoding),
        }
    }
}
