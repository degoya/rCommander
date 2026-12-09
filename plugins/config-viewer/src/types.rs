//! The viewer world's shapes, mirrored one to one from `docs/plugins.md` ("The worlds"), so the
//! guest binding (`src/guest.rs`) maps each to its WIT twin without logic of its own. `purpose`
//! and `theme` are not mirrored: the viewer answers the same for the Lister and Quick View and
//! names token classes, never colours. Beside them the file's [`Format`] and the setting
//! `encoding`.
//!
//! The shapes every bundled viewer shares are `rc-plugin-kit`'s (RC-120-29), re-exported here. A
//! configuration file uses every class but `function`.

use rc_plugin_text::Encoding;

pub use rc_plugin_kit::types::{
    Document, Failure, FailureKind, Output, Sink, Source, Token, TokenClass, TreeNode,
};

/// The setting `encoding` (`manifest.toml`, `[[settings]]`): `None` for `auto`, which `open`
/// resolves from the file, else the encoding it names. A value the manifest does not offer is
/// `auto`.
#[must_use]
pub fn encoding_setting(value: Option<&str>) -> Option<Encoding> {
    value.and_then(|value| value.parse().ok())
}

/// The syntax a file is read in, chosen by its name.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Format {
    /// `.ini`, `.inf`, `.cfg`, `.conf`, `.editorconfig`, `.gitconfig`, `.gitmodules`, `.npmrc`,
    /// systemd units (`.service`, `.timer`, ...): `[section]`, `key = value`, `;` and `#`
    /// comments.
    #[default]
    Ini,
    /// A Windows registry export, `.reg`: `[HKEY_...]` keys, `"name"=` and `@=` values typed
    /// `dword:` or `hex(...):`.
    Registry,
    /// `.env`: `KEY=value`, `export`, quoted values over lines.
    Env,
    /// Java `.properties`: `key=value`, `key: value` or `key value`, `\` continuing a value.
    Properties,
    /// TOML, `Cargo.lock` too.
    Toml,
    /// `.gitignore`, `.gitattributes` and `.dockerignore`: a pattern a line, attributes after it.
    Lines,
    /// A Visual Studio solution, `.sln`: `Project(...)` and `GlobalSection(...)` blocks and the
    /// `key = value` lines inside them.
    Solution,
}

impl Format {
    /// The format of a file named `name`; INI for any name not otherwise known.
    #[must_use]
    pub fn from_name(name: &str) -> Self {
        let name = name.to_ascii_lowercase();
        if name == "cargo.lock" {
            return Self::Toml;
        }
        if name.starts_with(".env.") {
            return Self::Env;
        }
        match name.rsplit_once('.').map(|(_, extension)| extension) {
            Some("reg") => Self::Registry,
            Some("env") => Self::Env,
            Some("properties") => Self::Properties,
            Some("toml") => Self::Toml,
            Some("gitignore" | "gitattributes" | "dockerignore") => Self::Lines,
            Some("sln") => Self::Solution,
            _ => Self::Ini,
        }
    }
}
