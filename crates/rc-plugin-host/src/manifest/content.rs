//! A content plugin's manifest (RC-120-42): `[content]` with the prefix its fields go by, a
//! `[match]` that claims the files it reads, and no grant - it reaches the one file of the call
//! through `source` and nothing else (`docs/plugins.md`, "Content (WDX)").

use anyhow::{Result, bail};

use super::PluginManifest;
use super::names::validate_names;
use super::validate::{older_than, validate_match};

/// The first contract with the content world.
const CONTENT_API_VERSION: &str = "0.8.0";

const MAX_PREFIX_CHARS: usize = 16;

pub(super) fn validate_content(manifest: &PluginManifest) -> Result<()> {
    if older_than(&manifest.api_version, CONTENT_API_VERSION) {
        bail!("a content plugin needs api_version {CONTENT_API_VERSION} or later");
    }
    // `[packer]` and `[secrets]` are refused for every other kind in `validate_kind`.
    if manifest.viewer.is_some() {
        bail!("a content plugin has no [viewer] section");
    }
    let Some(content) = &manifest.content else {
        bail!("a content manifest needs a [content] section");
    };
    let prefix = content.prefix.as_str();
    if !(1..=MAX_PREFIX_CHARS).contains(&prefix.len())
        || !prefix
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
    {
        bail!("[content] prefix is 1 to {MAX_PREFIX_CHARS} characters of a-z, 0-9 and '_'");
    }
    validate_match(&manifest.matching)?;
    validate_names(
        &manifest.matching.names,
        manifest.metadata.min_app_version.as_deref(),
    )?;
    // The content world imports no granted interface (docs/plugins.md, "The worlds").
    if let Some(name) = manifest.capabilities.declared.keys().next() {
        bail!("a content plugin cannot be granted the capability `{name}`");
    }
    Ok(())
}

#[cfg(test)]
#[path = "content_tests.rs"]
mod tests;
