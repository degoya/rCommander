//! A package made from files on disk: what `rcommander plugin package` and `rc-plugin-pack`
//! (RC-120-93) both do around [`crate::package_plugin`], so a bundled plugin is packaged as an
//! author's is.

use std::path::Path;

use anyhow::{Context, Result, bail};
use ed25519_dalek::SigningKey;

use crate::{
    MAX_COMPONENT_BYTES, MAX_LOCALE_BYTES, MAX_MANIFEST_BYTES, ManifestDefaults, complete_manifest,
    package_plugin, public_key_base64, valid_language,
};

/// The files a package is made of, and where it goes.
pub struct PackageFiles<'a> {
    pub manifest: &'a Path,
    /// Shared manifest fields (`plugins/metadata.toml`): each one the manifest leaves out is
    /// written into the packaged copy.
    pub defaults: Option<&'a Path>,
    pub component: &'a Path,
    /// A folder of `<lang>.json` translations.
    pub locales: Option<&'a Path>,
    pub output: &'a Path,
}

/// Completes the manifest, builds the package - signed with `key`, or unsigned for development
/// mode - and writes it to `files.output`, whose folder is created. Answers its size in bytes.
///
/// # Errors
///
/// A file does not read or is over its limit, the package is refused
/// ([`crate::package_plugin`]), or the output cannot be written.
pub fn package_files(files: &PackageFiles<'_>, key: Option<&SigningKey>) -> Result<usize> {
    let source = String::from_utf8(read_limited(files.manifest, MAX_MANIFEST_BYTES as u64)?)
        .with_context(|| format!("{} is not UTF-8", files.manifest.display()))?;
    let component = read_limited(files.component, MAX_COMPONENT_BYTES)?;
    let locales = match files.locales {
        Some(directory) => read_locales(directory)?,
        None => Vec::new(),
    };
    let defaults = files.defaults.map(ManifestDefaults::read).transpose()?;
    // The public half comes from the key itself; its name is not in a PEM, so `key_id` is the
    // manifest's or the shared file's.
    let public_key = key.map(public_key_base64);
    let manifest = complete_manifest(&source, defaults.as_ref(), public_key.as_deref())
        .with_context(|| format!("complete the manifest {}", files.manifest.display()))?;
    let archive = package_plugin(manifest.as_bytes(), &component, &locales, key)?;
    if let Some(parent) = files.output.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent).with_context(|| format!("create {}", parent.display()))?;
    }
    std::fs::write(files.output, &archive)
        .with_context(|| format!("write {}", files.output.display()))?;
    Ok(archive.len())
}

/// A file of at most `limit` bytes.
///
/// # Errors
///
/// The file does not read or is larger.
pub fn read_limited(path: &Path, limit: u64) -> Result<Vec<u8>> {
    let size = std::fs::metadata(path)
        .with_context(|| format!("open {}", path.display()))?
        .len();
    if size > limit {
        bail!("{} is larger than {limit} bytes", path.display());
    }
    std::fs::read(path).with_context(|| format!("read {}", path.display()))
}

/// `<folder>/<lang>.json`, sorted by language; any other file in the folder is refused.
fn read_locales(directory: &Path) -> Result<Vec<(String, Vec<u8>)>> {
    let mut locales = Vec::new();
    let entries = std::fs::read_dir(directory)
        .with_context(|| format!("read the locales folder {}", directory.display()))?;
    for entry in entries {
        let entry = entry?;
        if !entry.file_type()?.is_file() {
            continue;
        }
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let Some(language) = name.strip_suffix(".json").filter(|tag| valid_language(tag)) else {
            bail!("{name} is not a `<lang>.json` locale file");
        };
        let bytes = read_limited(&entry.path(), MAX_LOCALE_BYTES)?;
        locales.push((language.to_owned(), bytes));
    }
    locales.sort_by(|left, right| left.0.cmp(&right.0));
    Ok(locales)
}

#[cfg(test)]
#[path = "package_files_tests.rs"]
mod tests;
