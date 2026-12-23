//! The manifest of a tree of files: `[filesystem]` of a file system (RC-120-41) and of a connection
//! (RC-130-09), which adds `[connection]`, the form the person fills in, and the grants its server
//! needs - the entered address, the secret slots, the host's signature (`docs/plugins.md`, "File
//! system (WFX) and connection types").

use anyhow::{Result, bail};
use rc_plugin_api::filesystem::FilesystemFeature;
use serde::{Deserialize, Serialize};

use super::PluginManifest;
use super::grants::{NET_HTTP, SECRETS, SIGN, net_http_entered, secret_slots, sign, valid_slot};
use super::validate::older_than;

/// The first contract with the file-system and connection worlds.
const FILESYSTEM_API_VERSION: &str = "0.9.0";

const SCHEME_CHARS: std::ops::RangeInclusive<usize> = 2..=16;
/// The schemes rCommander has or keeps for itself: a plugin's paths never look like one of them.
const RESERVED_SCHEMES: [&str; 15] = [
    "file", "ftp", "ftps", "sftp", "ssh", "scp", "wsl", "mtp", "http", "https", "smb", "archive",
    "plugin", "device", "root",
];
/// The most fields one form has beside the address, the name and the secret slots.
const MAX_FIELDS: usize = 16;
const MAX_DEFAULT_CHARS: usize = 256;

/// `[filesystem]` (`filesystem` and `connection` kind, contract 0.9.0).
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FilesystemSection {
    /// What the tree's paths start with (`<scheme>:///`): `a-z` and `0-9`, a letter first, 2 to 16
    /// characters, none of rCommander's own.
    pub scheme: String,
    /// What it does beside listing and reading; none: a read-only tree.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub features: Vec<FilesystemFeature>,
    /// Names that differ only in case are different entries.
    #[serde(default)]
    pub case_sensitive: bool,
}

impl FilesystemSection {
    #[must_use]
    pub fn has(&self, feature: FilesystemFeature) -> bool {
        self.features.contains(&feature)
    }
}

/// `[connection]` (`connection` kind, contract 0.9.0; RC-130-09): the form's own fields. The
/// connection's name and address are rCommander's, its secret slots `[capabilities] secrets`.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ConnectionSection {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<ConnectionField>,
}

/// One text field of the form, read by the plugin through `connection.field`. It is stored in
/// clear and shown to the person; MCP gets no field. Nothing secret belongs into one.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ConnectionField {
    /// `a-z`, `0-9` and `_`, at most 32; its label is the plugin's text `field.<key>`.
    pub key: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub required: bool,
    /// What the form starts with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<String>,
}

pub(super) fn validate_filesystem(manifest: &PluginManifest) -> Result<()> {
    validate_tree(manifest, "a file system")?;
    if let Some(name) = manifest.capabilities.declared.keys().next() {
        bail!("a file system plugin cannot be granted the capability `{name}`; a connection can");
    }
    Ok(())
}

pub(super) fn validate_connection(manifest: &PluginManifest) -> Result<()> {
    validate_tree(manifest, "a connection")?;
    let Some(form) = &manifest.connection else {
        bail!("a connection manifest needs a [connection] section");
    };
    validate_form(form)?;
    if let Some(name) = manifest
        .capabilities
        .declared
        .keys()
        .find(|name| ![NET_HTTP, SECRETS, SIGN].contains(&name.as_str()))
    {
        bail!("a connection plugin cannot be granted the capability `{name}`");
    }
    if !net_http_entered(manifest)? {
        bail!("a connection plugin needs net_http = {{ entered = true }} to reach its server");
    }
    let slots = secret_slots(manifest)?;
    if let Some(slot) = slots
        .iter()
        .find(|slot| form.fields.iter().any(|field| field.key == **slot))
    {
        bail!("[connection] field `{slot}` is a secret slot as well");
    }
    sign(manifest)?;
    Ok(())
}

fn validate_tree(manifest: &PluginManifest, kind: &str) -> Result<()> {
    if older_than(&manifest.api_version, FILESYSTEM_API_VERSION) {
        bail!("{kind} plugin needs api_version {FILESYSTEM_API_VERSION} or later");
    }
    if manifest.viewer.is_some() || manifest.matching != super::MatchSection::default() {
        bail!("{kind} plugin has no [viewer] section and claims no file in [match]");
    }
    let Some(tree) = &manifest.filesystem else {
        bail!("{kind} manifest needs a [filesystem] section");
    };
    let scheme = tree.scheme.as_str();
    if !SCHEME_CHARS.contains(&scheme.len())
        || !scheme.starts_with(|first: char| first.is_ascii_lowercase())
        || !scheme
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
    {
        bail!("[filesystem] scheme is 2 to 16 characters of a-z and 0-9, a letter first");
    }
    if RESERVED_SCHEMES.contains(&scheme) {
        bail!("[filesystem] scheme `{scheme}` is rCommander's own");
    }
    validate_features(tree)
}

/// A feature named once, and only with what it cannot do without.
fn validate_features(tree: &FilesystemSection) -> Result<()> {
    use FilesystemFeature as Feature;
    for (index, feature) in tree.features.iter().enumerate() {
        let name = feature.as_str();
        if tree.features[..index].contains(feature) {
            bail!("[filesystem] features names `{name}` twice");
        }
        let needs = match feature {
            Feature::Write | Feature::FreeSpace => None,
            Feature::RenameFolders => Some(Feature::Rename),
            _ => Some(Feature::Write),
        };
        if let Some(needs) = needs.filter(|needs| !tree.has(*needs)) {
            bail!("[filesystem] feature `{name}` needs `{}`", needs.as_str());
        }
    }
    // A part file is what `append` continues, and a whole write leaves none.
    if tree.has(Feature::WholeWrites) && tree.has(Feature::Append) {
        bail!("[filesystem] features names `append` and `whole_writes`; a tree has one of them");
    }
    Ok(())
}

fn validate_form(form: &ConnectionSection) -> Result<()> {
    if form.fields.len() > MAX_FIELDS {
        bail!("[connection] names more than {MAX_FIELDS} fields");
    }
    for (index, field) in form.fields.iter().enumerate() {
        let key = field.key.as_str();
        if !valid_slot(key) || form.fields[..index].iter().any(|other| other.key == key) {
            bail!("[connection] field `{key}` is not a plain name, or twice");
        }
        if let Some(default) = &field.default
            && (default.chars().count() > MAX_DEFAULT_CHARS
                || default.chars().any(char::is_control))
        {
            bail!("[connection] field `{key}` has a default that is no line of text");
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "filesystem_tests.rs"]
mod tests;
