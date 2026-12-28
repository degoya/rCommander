//! The sections of a manifest: the plugin type, `[match]` (its `names` in `names.rs`),
//! `[viewer]`, `[packer]`, `[content]`, `[capabilities]`, `[metadata]` and `[[settings]]`.
//!
//! Copied and adapted from rDownloader's `crates/rd-plugin-host/src/manifest/sections.rs` at
//! commit 26c8592a6: `[metadata]` and the capture of unknown capabilities as they were;
//! `[match]` and `[viewer]` instead of `[provider]` and `[extension]` (`docs/plugins.md`, "The
//! manifest"); `[[settings]]` at the top level with `key`, `type`, `values` and `default`.

use std::collections::BTreeMap;

use rc_plugin_api::{packer::PackerFeature, viewer::Output};
use serde::{Deserialize, Serialize};

use super::names;

/// What a plugin is. The type decides which world it is instantiated against.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PluginType {
    /// Shows a file in Lister and Quick View (`world viewer-plugin`).
    Viewer,
    /// A password manager as the source of a connection's secret (`world secrets-plugin`,
    /// contract 0.3.0, RC-100-33).
    Secrets,
    /// A server inventory whose hosts become connections (`world inventory-plugin`, contract
    /// 0.4.0, RC-100-39).
    Inventory,
    /// Two files of the kinds its `[match]` claims compared by structure (`world compare-plugin`,
    /// contract 0.6.0, RC-100-41).
    Compare,
    /// An archive format read, and with its `features` written, through the archive view
    /// (`world packer-plugin`, contract 0.7.0, RC-120-40).
    Packer,
    /// Fields read from a file for columns and sorting (`world content-plugin`, contract 0.8.0,
    /// RC-120-42).
    Content,
    /// A tree of its own in the drive bar (`world filesystem-plugin`, contract 0.9.0, RC-120-41).
    Filesystem,
    /// A tree on the server of a connection the person set up (`world connection-plugin`,
    /// contract 0.9.0, RC-130-09).
    Connection,
    /// Anything this build does not know - the kinds of later stages included; refused by
    /// validation rather than treated as a viewer.
    Unknown(String),
}

impl PluginType {
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Viewer => "viewer",
            Self::Secrets => "secrets",
            Self::Inventory => "inventory",
            Self::Compare => "compare",
            Self::Packer => "packer",
            Self::Content => "content",
            Self::Filesystem => "filesystem",
            Self::Connection => "connection",
            Self::Unknown(value) => value,
        }
    }

    /// The compute time of one call when `[limits]` names none.
    #[must_use]
    pub fn default_timeout_milliseconds(&self) -> u64 {
        match self {
            // A comparison reads two whole files, as a viewer's `open` reads one; a packer's
            // `open` and each `list` batch read an archive's headers, and its bulk calls run
            // against this time without a byte moved (`docs/plugins.md`, "Packer (WCX)").
            Self::Viewer | Self::Compare | Self::Packer => {
                crate::limits::DEFAULT_VIEWER_TIMEOUT_MILLISECONDS
            }
            Self::Secrets => crate::limits::DEFAULT_SECRETS_TIMEOUT_MILLISECONDS,
            Self::Content => crate::limits::DEFAULT_CONTENT_TIMEOUT_MILLISECONDS,
            // A small call; `read` and `write` run against this time without a byte moved.
            Self::Inventory | Self::Filesystem | Self::Connection | Self::Unknown(_) => {
                crate::limits::DEFAULT_TIMEOUT_MILLISECONDS
            }
        }
    }
}

impl Serialize for PluginType {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for PluginType {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = String::deserialize(deserializer)?;
        Ok(match raw.as_str() {
            "viewer" => Self::Viewer,
            "secrets" => Self::Secrets,
            "inventory" => Self::Inventory,
            "compare" => Self::Compare,
            "packer" => Self::Packer,
            "content" => Self::Content,
            "filesystem" => Self::Filesystem,
            "connection" => Self::Connection,
            _ => Self::Unknown(raw),
        })
    }
}

/// `[match]`: which files the plugin is offered, decided by rCommander without running it.
/// Replaces Total Commander's detect strings.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct MatchSection {
    /// Lower-case extensions without the dot.
    #[serde(default)]
    pub extensions: Vec<String>,
    /// Whole file names, case-insensitive, `*` the only wildcard (RC-100-80, `names.rs`):
    /// `Dockerfile`, `Dockerfile.*`, `.env.*`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub names: Vec<String>,
    /// Leading bytes, any one of which claims the file.
    #[serde(default)]
    pub magic: Vec<MagicManifest>,
    /// Larger files are not offered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_size: Option<u64>,
}

/// Bytes at an offset: `{ offset = 0, hex = "25504446" }`.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct MagicManifest {
    #[serde(default)]
    pub offset: u64,
    pub hex: String,
}

impl MagicManifest {
    /// The bytes `hex` spells; `None` for anything but pairs of hex digits.
    #[must_use]
    pub fn bytes(&self) -> Option<Vec<u8>> {
        if self.hex.is_empty()
            || !self.hex.len().is_multiple_of(2)
            || !self.hex.bytes().all(|byte| byte.is_ascii_hexdigit())
        {
            return None;
        }
        (0..self.hex.len())
            .step_by(2)
            .map(|at| u8::from_str_radix(self.hex.get(at..at + 2)?, 16).ok())
            .collect()
    }
}

impl MatchSection {
    /// How many leading bytes of a file [`Self::matches`] needs to see.
    #[must_use]
    pub fn head_length(&self) -> usize {
        self.magic
            .iter()
            .map(|magic| {
                usize::try_from(magic.offset)
                    .unwrap_or(usize::MAX)
                    .saturating_add(magic.hex.len() / 2)
            })
            .max()
            .unwrap_or(0)
    }

    /// Whether a file named `file_name` of `size` bytes, starting with `head`, is offered: a
    /// name, an extension or a magic matches, and it is not larger than `max_size`.
    #[must_use]
    pub fn matches(&self, file_name: &str, head: &[u8], size: u64) -> bool {
        self.rank(file_name, head, size).is_some()
    }

    /// How strongly the file is claimed, the best of the plugin's matches; `None` when it is not
    /// offered at all (nothing matches, or it is larger than `max_size`).
    #[must_use]
    pub fn rank(&self, file_name: &str, head: &[u8], size: u64) -> Option<MatchRank> {
        if self.max_size.is_some_and(|max| size > max) {
            return None;
        }
        let named = |pattern: bool| {
            self.names
                .iter()
                .filter(|name| names::is_pattern(name) == pattern)
                .any(|name| names::name_matches(name, file_name))
        };
        let extension = file_name
            .rsplit_once('.')
            .map(|(_, extension)| extension.to_ascii_lowercase());
        let by_extension = || {
            extension
                .as_deref()
                .is_some_and(|extension| self.extensions.iter().any(|known| known == extension))
        };
        let by_magic = || {
            self.magic.iter().any(|magic| {
                let (Some(bytes), Ok(offset)) = (magic.bytes(), usize::try_from(magic.offset))
                else {
                    return false;
                };
                head.get(offset..offset.saturating_add(bytes.len())) == Some(bytes.as_slice())
            })
        };
        if named(false) {
            Some(MatchRank::Name)
        } else if by_extension() {
            Some(MatchRank::Extension)
        } else if named(true) {
            Some(MatchRank::Pattern)
        } else if by_magic() {
            Some(MatchRank::Magic)
        } else {
            None
        }
    }
}

/// How a plugin claims a file, strongest first: the order in which the plugins are asked
/// (RC-100-80). An exact name beats every extension, an extension every name pattern, so
/// `Dockerfile` and `Dockerfile.dev` go to the plugin naming them while `Dockerfile.toml`
/// stays with the one claiming `toml`.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum MatchRank {
    /// A name without `*`.
    Name,
    /// `[match] extensions`.
    Extension,
    /// A name with `*`.
    Pattern,
    /// `[match] magic`.
    Magic,
}

/// `[viewer]`: the outputs the plugin may offer; `open` naming another is refused.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ViewerSection {
    pub outputs: Vec<Output>,
}

/// `[packer]` (`packer` kind, contract 0.7.0; RC-120-40): the format a packer reads and what it
/// does beside listing, extracting and testing, which every packer does.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PackerSection {
    /// The format's name in the pack dialog and for `archives_pack`: `a-z`, `0-9` and `_`, 2 to
    /// 16 characters, never a built-in format's.
    pub format: String,
    /// `pack`, `modify`, `delete`, and with `pack` also `level` (the compression level changes
    /// what it writes); `encrypt` is in the contract and refused until the pack dialog has its
    /// password field.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub features: Vec<PackerFeature>,
}

/// `[content]` (`content` kind, contract 0.8.0; RC-120-42).
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ContentSection {
    /// The name the plugin's fields go by (`<prefix>.<field>`): `a-z`, `0-9` and `_`, 1 to 16
    /// characters.
    pub prefix: String,
}

/// `[secrets]` (`secrets` kind, contract 0.5.0; RC-100-38): what a secret source does besides
/// handing out a value.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SecretsSection {
    /// A PAM system: the secret is lent for a session (`checkout`) and given back when it ends
    /// (`checkin`); the engine never asks such a source's `get`.
    #[serde(default)]
    pub checkout: bool,
}

/// The grants a manifest asks for, each one WIT interface.
///
/// Stage 1 knows the names of rDownloader's grants and the new `tool`, so a manifest naming one
/// is told it is not available to its kind, and an unknown name is refused as unknown; their
/// shapes are read with the stages that link them (`docs/plugins.md`, "Capabilities and rights").
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct Capabilities {
    #[serde(flatten)]
    pub declared: BTreeMap<String, toml::Value>,
}

/// Every grant a stage links: `http`, `net`, the secret slots, the host's signature (RC-130-09), a
/// password manager's CLI.
pub const KNOWN_CAPABILITIES: [&str; 5] = ["net_http", "net_stream", "secrets", "sign", "tool"];

/// Authorship and presentation, shown in the install preview.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PluginMetadata {
    pub description: String,
    pub author: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub homepage: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub support_url: Option<String>,
    /// SPDX licence identifier.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub license: Option<String>,
    /// The first rCommander release that runs the plugin; installation is refused below it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_app_version: Option<String>,
}

/// What kind of value a plugin setting holds.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SettingKind {
    /// One of `values`.
    Choice,
    /// Free text within the host's rule (`manifest/settings.rs`).
    Text,
}

/// `[[settings]]`: one value the person sets on the plugin's page, stored as the rCommander
/// setting `plugin.<id>.<key>` and read by the plugin through `settings.setting` (contract
/// 0.2.0). Replaces TC's configuration dialogs and INI files.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SettingManifest {
    /// Lower-case letters, digits and underscores; its label is the plugin's code
    /// `<slug>.setting.<key>`.
    pub key: String,
    #[serde(rename = "type")]
    pub kind: SettingKind,
    /// A choice's values, in the order offered.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub values: Vec<String>,
    /// Text only: several lines, edited as a text area.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub multiline: bool,
    /// What the plugin is told while the person leaves the setting alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<String>,
    /// Text only: a secret such as an access token (RC-100-36) - shown hidden on the plugin's page and
    /// never in an MCP answer.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub masked: bool,
}
