//! `validate_manifest` and its checks, in the order of the refusals an author sees: the
//! compatibility gates first, then identity, the kind's sections, grants, limits, metadata.
//!
//! Copied and adapted from rDownloader's `crates/rd-plugin-host/src/manifest/validate.rs` and
//! `manifest/checks.rs` at commit 26c8592a6 (`validate_metadata`, `bounded_text`), with
//! rCommander's sections in place of the provider and extension checks.

use anyhow::{Context, Result, bail};
use base64::Engine as _;

use super::content::validate_content;
use super::filesystem::{validate_connection, validate_filesystem};
use super::grants::{
    NET_HTTP, SECRETS, asks_for_address, net_http, net_http_entered, secret_slots,
};
use super::names::validate_names;
use super::packer::validate_packer;
use super::sections::KNOWN_CAPABILITIES;
use super::settings::validate_settings;
use super::{
    MANIFEST_VERSION, ManifestRejection, MatchSection, PluginManifest, PluginMetadata, PluginType,
    SUPPORTED_API_VERSIONS,
};

const MAX_NAME_CHARS: usize = 64;
const MAX_KEY_ID_CHARS: usize = 64;
const MAX_DESCRIPTION_CHARS: usize = 500;
const MAX_AUTHOR_CHARS: usize = 120;
const MAX_LICENSE_CHARS: usize = 64;
const MAX_URL_CHARS: usize = 256;
/// `[match]`: how many extensions and magics one plugin claims, and how long each is.
const MAX_EXTENSIONS: usize = 64;
const MAX_EXTENSION_CHARS: usize = 16;
const MAX_MAGICS: usize = 16;
const MAX_MAGIC_OFFSET: u64 = 4096;
const MAX_MAGIC_BYTES: usize = 32;
/// The contracts before the secrets world (RC-100-33): a secret source never names one.
const BEFORE_SECRETS: [&str; 2] = ["0.1.0", "0.2.0"];
/// The contracts before the inventory world (RC-100-39): an inventory never names one.
const BEFORE_INVENTORY: [&str; 3] = ["0.1.0", "0.2.0", "0.3.0"];
/// The first contract whose secret sources reach an entered address (RC-130-11).
const SOURCE_NETWORK_API_VERSION: &str = "0.9.0";
/// The contracts before `checkout` and `checkin` (RC-100-38): a lending source never names one.
const BEFORE_CHECKOUT: [&str; 4] = ["0.1.0", "0.2.0", "0.3.0", "0.4.0"];
/// The contracts before the compare world (RC-100-41): a compare plugin never names one.
const BEFORE_COMPARE: [&str; 5] = ["0.1.0", "0.2.0", "0.3.0", "0.4.0", "0.5.0"];

pub(crate) fn validate_manifest(manifest: &PluginManifest) -> Result<()> {
    if manifest.manifest_version != MANIFEST_VERSION {
        return Err(ManifestRejection::Version {
            found: manifest.manifest_version,
            expected: MANIFEST_VERSION,
        }
        .into());
    }
    if let PluginType::Unknown(value) = &manifest.plugin_type {
        return Err(ManifestRejection::Unknown {
            kind: "plugin_type",
            value: value.clone(),
        }
        .into());
    }
    if !SUPPORTED_API_VERSIONS.contains(&manifest.api_version.as_str()) {
        return Err(ManifestRejection::Unknown {
            kind: "api_version",
            value: manifest.api_version.clone(),
        }
        .into());
    }
    if let Some(name) = manifest
        .capabilities
        .declared
        .keys()
        .find(|name| !KNOWN_CAPABILITIES.contains(&name.as_str()))
    {
        return Err(ManifestRejection::Unknown {
            kind: "capability",
            value: name.clone(),
        }
        .into());
    }
    validate_identity(manifest)?;
    validate_kind(manifest)?;
    manifest.limits.check().map_err(anyhow::Error::msg)?;
    validate_settings(&manifest.settings)?;
    validate_metadata(&manifest.metadata)
}

fn validate_identity(manifest: &PluginManifest) -> Result<()> {
    if !is_uuid_v7(&manifest.id) {
        bail!("plugin id must be a lower-case UUIDv7");
    }
    bounded_text("name", &manifest.name, MAX_NAME_CHARS)?;
    if manifest.name.chars().any(char::is_control) {
        bail!("name must not hold control characters");
    }
    let version = semver::Version::parse(&manifest.version)
        .context("plugin version is not semantic versioning")?;
    // The version names a folder of the installation (RC-100-09), so it is the plain text SemVer
    // parsed, nothing a path could make more of.
    if version.to_string() != manifest.version {
        bail!("plugin version is not written the strict SemVer way");
    }
    bounded_text("key_id", &manifest.key_id, MAX_KEY_ID_CHARS)?;
    if !manifest.key_id.bytes().all(|byte| {
        byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_' | b'.')
    }) {
        bail!("key_id may only contain a-z, 0-9, '-', '_' and '.'");
    }
    let key = base64::engine::general_purpose::STANDARD
        .decode(manifest.public_key.as_bytes())
        .context("public_key is not base64")?;
    if key.len() != 32 {
        bail!("public_key is not a 32-byte Ed25519 key");
    }
    Ok(())
}

/// The sections a kind carries, and the grants it may hold.
fn validate_kind(manifest: &PluginManifest) -> Result<()> {
    if manifest.secrets.is_some() && manifest.plugin_type != PluginType::Secrets {
        bail!("only a secret source has a [secrets] section");
    }
    if manifest.packer.is_some() && manifest.plugin_type != PluginType::Packer {
        bail!("only a packer has a [packer] section");
    }
    if manifest.content.is_some() && manifest.plugin_type != PluginType::Content {
        bail!("only a content plugin has a [content] section");
    }
    let tree = matches!(
        manifest.plugin_type,
        PluginType::Filesystem | PluginType::Connection
    );
    if manifest.filesystem.is_some() && !tree {
        bail!("only a file system or a connection has a [filesystem] section");
    }
    if manifest.connection.is_some() && manifest.plugin_type != PluginType::Connection {
        bail!("only a connection plugin has a [connection] section");
    }
    match manifest.plugin_type {
        PluginType::Viewer => {
            let Some(viewer) = &manifest.viewer else {
                bail!("a viewer manifest needs a [viewer] section");
            };
            if viewer.outputs.is_empty() {
                bail!("[viewer] outputs must name at least one output");
            }
            for (index, output) in viewer.outputs.iter().enumerate() {
                if viewer.outputs[..index].contains(output) {
                    bail!("[viewer] outputs names `{}` twice", output.as_str());
                }
            }
            validate_match(&manifest.matching)?;
            validate_names(
                &manifest.matching.names,
                manifest.metadata.min_app_version.as_deref(),
            )?;
            // The viewer world imports no granted interface (docs/plugins.md, "The worlds").
            if let Some(name) = manifest.capabilities.declared.keys().next() {
                bail!("a viewer plugin cannot be granted the capability `{name}`");
            }
        }
        PluginType::Secrets => {
            if BEFORE_SECRETS.contains(&manifest.api_version.as_str()) {
                bail!("a secret source needs api_version 0.3.0 or later");
            }
            // It is asked for a connection's secret, never offered a file.
            if manifest.viewer.is_some()
                || !manifest.matching.extensions.is_empty()
                || !manifest.matching.names.is_empty()
                || !manifest.matching.magic.is_empty()
            {
                bail!("a secret source has no [viewer] section and claims no file in [match]");
            }
            validate_source_grants(manifest)?;
            if manifest.lends_secrets() && BEFORE_CHECKOUT.contains(&manifest.api_version.as_str())
            {
                bail!("[secrets] checkout needs api_version 0.5.0 or later");
            }
        }
        PluginType::Inventory => validate_inventory(manifest)?,
        PluginType::Compare => validate_compare(manifest)?,
        PluginType::Packer => validate_packer(manifest)?,
        PluginType::Content => validate_content(manifest)?,
        PluginType::Filesystem => validate_filesystem(manifest)?,
        PluginType::Connection => validate_connection(manifest)?,
        PluginType::Unknown(_) => unreachable!("unknown types are refused before this point"),
    }
    Ok(())
}

/// What a secret source reaches: a program on this machine (`net_http = { loopback = <port> }`), or
/// since contract 0.9.0 (RC-130-11) the server whose address the person entered, with the slots
/// that log it in there. The two never go together: a slot is bound to an entered address.
fn validate_source_grants(manifest: &PluginManifest) -> Result<()> {
    if let Some(name) = manifest
        .capabilities
        .declared
        .keys()
        .find(|name| name.as_str() != NET_HTTP && name.as_str() != SECRETS)
    {
        bail!("a secret source cannot be granted the capability `{name}`");
    }
    let slots = secret_slots(manifest)?;
    if !asks_for_address(manifest) {
        if !slots.is_empty() {
            bail!(
                "[capabilities] secrets needs net_http = {{ entered = true }} to be sent anywhere"
            );
        }
        net_http(manifest)?;
        return Ok(());
    }
    if older_than(&manifest.api_version, SOURCE_NETWORK_API_VERSION) {
        bail!(
            "a secret source needs api_version {SOURCE_NETWORK_API_VERSION} or later for \
             net_http = {{ entered = true }}"
        );
    }
    net_http_entered(manifest)?;
    Ok(())
}

/// An inventory (RC-100-39): asked for its hosts, never offered a file; it reaches the address
/// the person entered (`net_http = { entered = true }`) and names its token by slot (`secrets`),
/// and a slot means nothing without the request that carries it.
fn validate_inventory(manifest: &PluginManifest) -> Result<()> {
    if BEFORE_INVENTORY.contains(&manifest.api_version.as_str()) {
        bail!("an inventory needs api_version 0.4.0 or later");
    }
    if manifest.viewer.is_some()
        || !manifest.matching.extensions.is_empty()
        || !manifest.matching.names.is_empty()
        || !manifest.matching.magic.is_empty()
    {
        bail!("an inventory has no [viewer] section and claims no file in [match]");
    }
    if let Some(name) = manifest
        .capabilities
        .declared
        .keys()
        .find(|name| name.as_str() != NET_HTTP && name.as_str() != SECRETS)
    {
        bail!("an inventory cannot be granted the capability `{name}`");
    }
    let http = net_http_entered(manifest)?;
    if !secret_slots(manifest)?.is_empty() && !http {
        bail!("[capabilities] secrets needs net_http = {{ entered = true }} to be sent anywhere");
    }
    Ok(())
}

/// A compare plugin (RC-100-41): it claims the files it compares by extension or name in
/// `[match]` - both files of a pair are named, their heads are not read, so a magic would never
/// match - shows no document and is granted nothing; its `source` is the two files of the call.
fn validate_compare(manifest: &PluginManifest) -> Result<()> {
    if BEFORE_COMPARE.contains(&manifest.api_version.as_str()) {
        bail!("a compare plugin needs api_version 0.6.0 or later");
    }
    if manifest.viewer.is_some() {
        bail!("a compare plugin has no [viewer] section");
    }
    if !manifest.matching.magic.is_empty() {
        bail!("a compare plugin claims files by extension or name, not by magic");
    }
    validate_match(&manifest.matching)?;
    validate_names(
        &manifest.matching.names,
        manifest.metadata.min_app_version.as_deref(),
    )?;
    if let Some(name) = manifest.capabilities.declared.keys().next() {
        bail!("a compare plugin cannot be granted the capability `{name}`");
    }
    Ok(())
}

/// Whether `api_version` is a contract before `first`: every supported one listed before it.
pub(super) fn older_than(api_version: &str, first: &str) -> bool {
    SUPPORTED_API_VERSIONS
        .iter()
        .take_while(|version| **version != first)
        .any(|version| *version == api_version)
}

pub(super) fn validate_match(matching: &MatchSection) -> Result<()> {
    if matching.extensions.is_empty() && matching.names.is_empty() && matching.magic.is_empty() {
        bail!("[match] must name an extension, a name or a magic, or no file is ever offered");
    }
    if matching.extensions.len() > MAX_EXTENSIONS {
        bail!("[match] names more than {MAX_EXTENSIONS} extensions");
    }
    for (index, extension) in matching.extensions.iter().enumerate() {
        if extension.is_empty()
            || extension.len() > MAX_EXTENSION_CHARS
            || !extension.bytes().all(|byte| {
                byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
            })
            || matching.extensions[..index].contains(extension)
        {
            bail!("[match] extension `{extension}` is not a plain lower-case extension, or twice");
        }
    }
    if matching.magic.len() > MAX_MAGICS {
        bail!("[match] names more than {MAX_MAGICS} magics");
    }
    for magic in &matching.magic {
        let bytes = magic
            .bytes()
            .with_context(|| format!("[match] magic `{}` is not hex bytes", magic.hex))?;
        if bytes.len() > MAX_MAGIC_BYTES || magic.offset > MAX_MAGIC_OFFSET {
            bail!(
                "[match] magic reads at most {MAX_MAGIC_BYTES} bytes within the first {MAX_MAGIC_OFFSET}"
            );
        }
    }
    if matching.max_size == Some(0) {
        bail!("[match] max_size must be greater than zero");
    }
    Ok(())
}

fn validate_metadata(metadata: &PluginMetadata) -> Result<()> {
    bounded_text(
        "metadata.description",
        &metadata.description,
        MAX_DESCRIPTION_CHARS,
    )?;
    bounded_text("metadata.author", &metadata.author, MAX_AUTHOR_CHARS)?;
    if let Some(license) = &metadata.license {
        bounded_text("metadata.license", license, MAX_LICENSE_CHARS)?;
    }
    for (field, value) in [
        ("metadata.homepage", &metadata.homepage),
        ("metadata.support_url", &metadata.support_url),
    ] {
        let Some(value) = value else { continue };
        bounded_text(field, value, MAX_URL_CHARS)?;
        let url = url::Url::parse(value).with_context(|| format!("{field} is not a valid URL"))?;
        if url.scheme() != "https" {
            bail!("{field} must use https");
        }
    }
    if let Some(min_version) = &metadata.min_app_version {
        semver::Version::parse(min_version)
            .context("metadata.min_app_version is not semantic versioning")?;
    }
    Ok(())
}

fn bounded_text(field: &str, value: &str, limit: usize) -> Result<()> {
    if value.trim().is_empty() {
        bail!("{field} is required");
    }
    if value.chars().count() > limit {
        bail!("{field} exceeds {limit} characters");
    }
    Ok(())
}

/// `019d0000-0000-7000-8000-0000000000a1`: lower-case hex, version 7, the RFC 4122 variant.
pub(crate) fn is_uuid_v7(id: &str) -> bool {
    let bytes = id.as_bytes();
    bytes.len() == 36
        && bytes.iter().enumerate().all(|(index, byte)| match index {
            8 | 13 | 18 | 23 => *byte == b'-',
            _ => byte.is_ascii_digit() || (b'a'..=b'f').contains(byte),
        })
        && bytes[14] == b'7'
        && matches!(bytes[19], b'8' | b'9' | b'a' | b'b')
}
