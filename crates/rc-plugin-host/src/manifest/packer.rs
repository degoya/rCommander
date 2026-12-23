//! A packer's manifest (RC-120-40): `[packer]` with the format's name and its `features`, a
//! `[match]` that claims its archives, and no grant - a packer reaches the archive file, the
//! entries' sinks and the files to pack, each a handle the host opened, and nothing else
//! (`docs/plugins.md`, "Packer (WCX)").

use anyhow::{Result, bail};
use rc_plugin_api::packer::PackerFeature;

use super::PluginManifest;
use super::names::validate_names;
use super::validate::{older_than, validate_match};

/// The first contract with the packer world.
const PACKER_API_VERSION: &str = "0.7.0";

/// The first contract whose manifest may name the feature `level` (RC-130-05): it adds nothing to the
/// WIT, but a host of an earlier contract would refuse the manifest.
const LEVEL_API_VERSION: &str = "0.9.0";

const MIN_FORMAT_CHARS: usize = 2;
const MAX_FORMAT_CHARS: usize = 16;

/// The names of the formats rCommander reads or writes itself: a packer's `format` is never one of
/// them, so `archives_pack` and the pack dialog cannot mistake a plugin for a built-in format.
pub(crate) const BUILT_IN_FORMATS: [&str; 12] = [
    "zip", "7z", "tar", "tar_gz", "tar_xz", "tar_bz2", "tar_zst", "rar", "gz", "xz", "bz2", "zst",
];

pub(super) fn validate_packer(manifest: &PluginManifest) -> Result<()> {
    if older_than(&manifest.api_version, PACKER_API_VERSION) {
        bail!("a packer needs api_version {PACKER_API_VERSION} or later");
    }
    if manifest.viewer.is_some() {
        bail!("a packer has no [viewer] section");
    }
    let Some(packer) = &manifest.packer else {
        bail!("a packer manifest needs a [packer] section");
    };
    let format = packer.format.as_str();
    if !(MIN_FORMAT_CHARS..=MAX_FORMAT_CHARS).contains(&format.len())
        || !format
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
    {
        bail!(
            "[packer] format is {MIN_FORMAT_CHARS} to {MAX_FORMAT_CHARS} characters of a-z, 0-9 and '_'"
        );
    }
    if BUILT_IN_FORMATS.contains(&format) {
        bail!("[packer] format `{format}` is a format rCommander has built in");
    }
    for (index, feature) in packer.features.iter().enumerate() {
        if packer.features[..index].contains(feature) {
            bail!("[packer] features names `{}` twice", feature.as_str());
        }
    }
    // In the contract (`pack-options.password`), not in the pack dialog yet: a packer that could
    // only be handed no password would write archives the person believes encrypted.
    if packer.features.contains(&PackerFeature::Encrypt) {
        bail!("[packer] features cannot name `encrypt` yet");
    }
    if packer.features.contains(&PackerFeature::Level) {
        if older_than(&manifest.api_version, LEVEL_API_VERSION) {
            bail!("[packer] features `level` needs api_version {LEVEL_API_VERSION} or later");
        }
        if !packer.features.contains(&PackerFeature::Pack) {
            bail!("[packer] features names `level` without `pack`");
        }
    }
    validate_match(&manifest.matching)?;
    validate_names(
        &manifest.matching.names,
        manifest.metadata.min_app_version.as_deref(),
    )?;
    // The packer world imports no granted interface (docs/plugins.md, "The worlds").
    if let Some(name) = manifest.capabilities.declared.keys().next() {
        bail!("a packer plugin cannot be granted the capability `{name}`");
    }
    Ok(())
}

#[cfg(test)]
#[path = "packer_tests.rs"]
mod tests;
