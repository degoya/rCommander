//! What a package is before anything installs it: name, version, author, kind, the files it
//! claims, what it asks for and where its key stands - against the trust store and, for a
//! plugin installed already, the key it was installed under ([`KeyStatus::Changed`]).
//!
//! Copied and adapted from rDownloader's `crates/rd-plugin-host/src/preview.rs` at commit
//! 26c8592a6: the same archive the installer reads, the signature proven against the key its own
//! manifest names - so the publisher shown is the one that signed it - and the trust decision
//! reported instead of made. Nothing is written and no component compiled. Adapted: shown in the
//! window's dialog instead of a REST answer; rCommander's permissions (claimed extensions, names
//! and magics, the viewer's outputs, granted capabilities) instead of the repository index's.

use std::io::Cursor;

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

use crate::{
    FilesystemSection, PluginManifest, SECRETS, SIGN, check_app_version, format_package_digest,
    key_fingerprint,
    package::{MAX_PACKAGE_BYTES, read_archive},
    package_digest, parse_manifest,
    sign::{decode_public_key, verify_detached_bytes},
    validate_locales,
    verifier::{APP_VERSION, PluginVerifier},
};

/// Where the package's signing key stands on this installation.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum KeyStatus {
    /// Installing needs no further decision.
    Trusted,
    /// Installing asks for the key to be confirmed first, by its fingerprint.
    Untrusted,
    /// The key id is trusted for another key: refused.
    Mismatch,
    /// The key was revoked: refused, prompt included.
    Revoked,
    /// No signature: only development mode takes it, marked as such.
    Unsigned,
    /// The plugin is installed under another signing key: refused until the person removes it
    /// (RC-080-43), so the new key never inherits its settings, associations and port.
    Changed,
    /// The key is trusted already, but under another key id than the package names: refused, the
    /// author signs under [`PackagePreview::known_key_id`] (RC-130-15).
    OtherId,
}

/// What a plugin may do and reach, as the preview and the plugin list show it.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct Permissions {
    /// The extensions it claims (`[match] extensions`).
    pub extensions: Vec<String>,
    /// The file names it claims (`[match] names`, RC-100-80).
    #[serde(default)]
    pub names: Vec<String>,
    /// How many leading-byte patterns it claims files by.
    pub magics: usize,
    /// Those patterns, `<offset> <hex>` each.
    #[serde(default)]
    pub magic_patterns: Vec<String>,
    /// A viewer's outputs (`text`, `highlighted`, ...).
    pub outputs: Vec<String>,
    /// The granted capabilities beyond its kind's own interfaces, each with its target where it
    /// has one (`net_http localhost:8087`), so an update that moves the target asks again;
    /// empty for every viewer.
    pub capabilities: Vec<String>,
    /// What it may do besides, by the names of [`RIGHTS`] (RC-130-16).
    #[serde(default)]
    pub rights: Vec<String>,
}

impl Permissions {
    #[must_use]
    pub fn of(manifest: &PluginManifest) -> Self {
        Self {
            extensions: manifest.matching.extensions.clone(),
            names: manifest.matching.names.clone(),
            magics: manifest.matching.magic.len(),
            magic_patterns: manifest
                .matching
                .magic
                .iter()
                .map(|magic| format!("{} {}", magic.offset, magic.hex.to_ascii_lowercase()))
                .collect(),
            outputs: manifest
                .viewer
                .iter()
                .flat_map(|viewer| {
                    viewer
                        .outputs
                        .iter()
                        .map(|output| output.as_str().to_owned())
                })
                .collect(),
            capabilities: manifest
                .capabilities
                .declared
                .keys()
                .map(|name| crate::describe_capability(manifest, name))
                .collect(),
            rights: rights_of(manifest),
        }
    }

    /// What `newer` may do or reach beyond these, shown before an update is confirmed: its
    /// capabilities, the secrets it fills in itself from now on ([`ADDED_SENT`]), the files it is
    /// handed besides ([`ADDED_FILE`], [`ADDED_MAGIC`]) and its [`RIGHTS`]. A viewer's outputs are no right (RC-130-16).
    #[must_use]
    pub fn added_by(&self, newer: &Self) -> Vec<String> {
        let capabilities = newer
            .capabilities
            .iter()
            .filter(|capability| !self.grants(capability))
            .cloned();
        let extensions = newer
            .extensions
            .iter()
            .filter(|extension| !self.extensions.contains(extension))
            .map(|extension| format!("{ADDED_FILE}.{extension}"));
        let names = newer
            .names
            .iter()
            .filter(|name| !self.names.contains(name))
            .map(|name| format!("{ADDED_FILE}{name}"));
        let magics = newer
            .magic_patterns
            .iter()
            .filter(|magic| !self.magic_patterns.contains(magic))
            .map(|magic| format!("{ADDED_MAGIC}{magic}"));
        let rights = newer
            .rights
            .iter()
            .filter(|right| !self.rights.contains(right))
            .cloned();
        let sent = self.sent_by(newer);
        let sent = (!sent.is_empty()).then(|| format!("{ADDED_SENT}{}", sent.join(", ")));
        capabilities
            .chain(sent)
            .chain(extensions)
            .chain(names)
            .chain(magics)
            .chain(rights)
            .collect()
    }

    /// The slots these keep for the host's signature and `newer` fills into its requests.
    fn sent_by<'a>(&'a self, newer: &'a Self) -> Vec<&'a str> {
        let named = |permissions: &'a Self, read: fn(&'a str) -> Option<Vec<&'a str>>| {
            let lines = permissions.capabilities.iter();
            lines
                .filter_map(|line| read(line))
                .flatten()
                .collect::<Vec<&str>>()
        };
        let (filled, signed) = (named(newer, slots_of), named(newer, signed_slots_of));
        let mut sent = named(self, signed_slots_of);
        sent.retain(|slot| filled.contains(slot) && !signed.contains(slot));
        sent
    }

    /// Whether `capability` is among these; a list of secret slots is when each slot was, so one
    /// given up is nothing new.
    fn grants(&self, capability: &str) -> bool {
        if self.capabilities.iter().any(|known| known == capability) {
            return true;
        }
        let Some(slots) = slots_of(capability) else {
            return false;
        };
        let known: Vec<&str> = self
            .capabilities
            .iter()
            .filter_map(|known| slots_of(known))
            .flatten()
            .collect();
        slots.into_iter().all(|slot| known.contains(&slot))
    }
}

/// The slots of a `secrets a, b` line of [`crate::describe_capability`]; `None` for another grant.
fn slots_of(capability: &str) -> Option<Vec<&str>> {
    let slots = capability.strip_prefix(SECRETS)?.strip_prefix(' ')?;
    Some(slots.split(", ").collect())
}

/// The slots of a `sign <scheme> <service>: a, b` line.
fn signed_slots_of(capability: &str) -> Option<Vec<&str>> {
    let grant = capability.strip_prefix(SIGN)?.strip_prefix(' ')?;
    let (_, slots) = grant.split_once(": ")?;
    Some(slots.split(", ").collect())
}

/// What [`Permissions::added_by`] names newly claimed files with: `.<extension>` or a file name
/// after it, so no name can pass for a right.
pub const ADDED_FILE: &str = "file ";
/// The same for files claimed by their bytes, a [`Permissions::magic_patterns`] line after it.
pub const ADDED_MAGIC: &str = "magic ";

/// The same for secret slots that were used for the host's signature alone and that the plugin
/// fills into its requests from now on, their names after it (RC-130-30).
pub const ADDED_SENT: &str = "sends ";

/// What a manifest lets a plugin do outside `[capabilities]`, each a name the window has words for.
/// Features the preview says in one sentence are one right.
pub const RIGHTS: &[&str] = &[
    "tree_write",
    "tree_mkdir",
    "tree_rename",
    "tree_delete",
    "tree_times",
    "pack_create",
    "pack_modify",
    "pack_delete",
    "lends_secrets",
    "told_server",
];

/// The [`RIGHTS`] of `manifest`, in their order: the features of `[filesystem]` and `[packer]` that
/// change something, and what `[secrets] checkout` brings. `free_space`, `whole_writes` and `level`
/// say how, not what more.
fn rights_of(manifest: &PluginManifest) -> Vec<String> {
    use rc_plugin_api::{filesystem::FilesystemFeature as Tree, packer::PackerFeature as Pack};

    let tree = |features: &[Tree]| {
        manifest
            .filesystem
            .as_ref()
            .is_some_and(|tree| features.iter().any(|feature| tree.has(*feature)))
    };
    let packs = |feature: Pack| {
        manifest
            .packer
            .as_ref()
            .is_some_and(|packer| packer.features.contains(&feature))
    };
    let held = [
        tree(&[Tree::Write, Tree::Append]),
        tree(&[Tree::Mkdir]),
        tree(&[Tree::Rename, Tree::RenameFolders]),
        tree(&[Tree::Delete]),
        tree(&[Tree::SetMtime, Tree::SetAttributes]),
        packs(Pack::Pack),
        packs(Pack::Modify),
        packs(Pack::Delete),
        manifest.lends_secrets(),
        manifest.lends_for_target(),
    ];
    RIGHTS
        .iter()
        .zip(held)
        .filter(|(_, held)| *held)
        .map(|(right, _)| (*right).to_owned())
        .collect()
}

/// Everything the install preview shows.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct PackagePreview {
    pub id: String,
    pub name: String,
    pub version: String,
    /// `viewer`.
    pub plugin_type: String,
    pub api_version: String,
    pub min_app_version: Option<String>,
    pub description: String,
    pub author: String,
    pub homepage: Option<String>,
    pub license: Option<String>,
    /// [`crate::package_digest`] in 64 lower-case hex characters.
    pub package_digest: String,
    pub size: u64,
    pub key_id: String,
    /// The signing key's fingerprint; `None` for an unsigned package.
    pub fingerprint: Option<String>,
    pub key: KeyStatus,
    /// The key id the key is trusted under, for [`KeyStatus::OtherId`].
    #[serde(default)]
    pub known_key_id: Option<String>,
    pub permissions: Permissions,
    /// This exact package was withdrawn by its digest.
    pub withdrawn: bool,
    /// Why this build cannot run it, when it cannot; the install refuses it for the same reason.
    pub incompatible: Option<String>,
    /// The tree of a file-system or connection plugin; whoever shows a preview names it in a
    /// shape of its own.
    #[serde(skip)]
    pub filesystem: Option<FilesystemSection>,
}

impl PackagePreview {
    /// Whether confirming can install anything: not withdrawn, compatible, its key neither
    /// revoked, a mismatch, changed nor known under another id, and unsigned only in development
    /// mode.
    #[must_use]
    pub fn installable(&self, development_mode: bool) -> bool {
        !self.withdrawn
            && self.incompatible.is_none()
            && match self.key {
                KeyStatus::Trusted | KeyStatus::Untrusted => true,
                KeyStatus::Unsigned => development_mode,
                KeyStatus::Mismatch
                | KeyStatus::Revoked
                | KeyStatus::Changed
                | KeyStatus::OtherId => false,
            }
    }
}

/// Reads one `.rcplug` and describes it without installing it.
///
/// Refuses what is no package at all - an unreadable archive, a manifest that does not parse, a
/// signature that does not hold for the key the manifest names. Everything else is a finding: a
/// package for another contract is described and marked incompatible.
///
/// # Errors
///
/// As above.
pub fn preview_package(bytes: &[u8], verifier: &PluginVerifier) -> Result<PackagePreview> {
    let size = u64::try_from(bytes.len())?;
    ensure!(
        size > 0 && size <= MAX_PACKAGE_BYTES,
        "the package is empty or larger than {MAX_PACKAGE_BYTES} bytes"
    );
    let (manifest_bytes, component, signature, locales) = read_archive(Cursor::new(bytes))?;
    let manifest = parse_manifest(&manifest_bytes)?;
    let digest = package_digest(&manifest_bytes, &component, &locales);
    let incompatible = check_app_version(&manifest, APP_VERSION)
        .and_then(|()| validate_locales(&manifest.id, &locales))
        .err()
        .map(|error| format!("{error:#}"));
    let declared = decode_public_key(&manifest.public_key)?;
    let changed = verifier
        .installed_keys
        .changed(&manifest.id, Some(&key_fingerprint(&declared)));
    let mut known_key_id = None;
    let (fingerprint, key) = match signature {
        Some(signature) => {
            verify_detached_bytes(&declared, &digest, &signature)
                .context("the package is not signed by the key its manifest names")?;
            let fingerprint = key_fingerprint(&declared);
            let key = if verifier.revoked_keys.contains(&fingerprint)? {
                KeyStatus::Revoked
            } else if changed {
                KeyStatus::Changed
            } else {
                match verifier.trusted_keys.key(&manifest.key_id)? {
                    Some(trusted) if trusted == declared => KeyStatus::Trusted,
                    Some(_) => KeyStatus::Mismatch,
                    None => {
                        known_key_id = verifier.trusted_keys.key_id_of(&declared)?;
                        if known_key_id.is_some() {
                            KeyStatus::OtherId
                        } else {
                            KeyStatus::Untrusted
                        }
                    }
                }
            };
            (Some(fingerprint), key)
        }
        None if changed => (None, KeyStatus::Changed),
        None => (None, KeyStatus::Unsigned),
    };
    Ok(PackagePreview {
        id: manifest.id.clone(),
        name: manifest.name.clone(),
        version: manifest.version.clone(),
        plugin_type: manifest.plugin_type.as_str().to_owned(),
        api_version: manifest.api_version.clone(),
        min_app_version: manifest.metadata.min_app_version.clone(),
        description: manifest.metadata.description.clone(),
        author: manifest.metadata.author.clone(),
        homepage: manifest.metadata.homepage.clone(),
        license: manifest.metadata.license.clone(),
        package_digest: format_package_digest(&digest),
        size,
        key_id: manifest.key_id.clone(),
        fingerprint,
        key,
        known_key_id,
        permissions: Permissions::of(&manifest),
        withdrawn: verifier.revoked.contains(&digest)?,
        incompatible,
        filesystem: manifest.filesystem,
    })
}

#[cfg(test)]
#[path = "preview_tests.rs"]
mod tests;
