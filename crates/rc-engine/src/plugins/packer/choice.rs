//! Which packer opens a file (RC-120-40, RC-130-06): the one decision behind the panel, Enter,
//! typed paths, the archive jobs, the search in archives and the MCP tools.
//!
//! Asked only after the built-in formats, which `rc_vfs::detect_format_with` finds by a file's
//! first bytes. The person's word in `plugins.associations` comes before the manifests:
//! `<extension>=no-packer` takes the extension from every packer, `<extension>=<plugin id>` gives
//! it to that one, whatever its manifest claims. The id of a plugin that is no enabled packer - a
//! viewer's, one switched off or gone - says nothing here, and neither does one given an
//! extension of the built-in formats.

use std::{collections::BTreeMap, sync::Arc};

use rc_plugin_host::{InstalledPlugin, MatchSection};

use crate::{archives::opens_on_enter, settings::NO_PACKER};

/// The installed, enabled packers and what the person said about their extensions, as of one
/// moment.
#[derive(Clone, Debug, Default)]
pub(crate) struct PackerChoice {
    installed: Arc<Vec<InstalledPlugin>>,
    associations: BTreeMap<String, String>,
}

impl PackerChoice {
    pub(super) fn new(
        installed: Arc<Vec<InstalledPlugin>>,
        associations: BTreeMap<String, String>,
    ) -> Self {
        Self {
            installed,
            associations,
        }
    }

    pub(super) fn is_empty(&self) -> bool {
        self.installed.is_empty()
    }

    /// How many leading bytes [`Self::packer_for`] needs to see.
    pub(super) fn head_length(&self) -> usize {
        self.installed
            .iter()
            .map(|package| package.manifest.matching.head_length())
            .max()
            .unwrap_or(0)
    }

    /// The packer that opens the file `name` of `size` bytes starting with `head`.
    pub(super) fn packer_for(
        &self,
        name: &str,
        head: &[u8],
        size: u64,
    ) -> Option<&InstalledPlugin> {
        let claims = self
            .installed
            .iter()
            .map(|package| (package.manifest.id.as_str(), &package.manifest.matching));
        let at = chosen(claims, &self.associations, name, head, size)?;
        self.installed.get(at)
    }

    /// Whether a packer opens the file `name`, by its name alone: what Enter and the search look
    /// into. The file itself is judged when it is opened.
    pub(crate) fn opens(&self, name: &str) -> bool {
        self.packer_for(name, &[], 0).is_some()
    }
}

/// The position in `packers` - each its id and its `[match]` - of the one that opens the file.
fn chosen<'a>(
    mut packers: impl Iterator<Item = (&'a str, &'a MatchSection)> + Clone,
    associations: &BTreeMap<String, String>,
    name: &str,
    head: &[u8],
    size: u64,
) -> Option<usize> {
    let word = name
        .rsplit_once('.')
        .and_then(|(_, extension)| associations.get(&extension.to_ascii_lowercase()));
    if let Some(word) = word {
        if word == NO_PACKER {
            return None;
        }
        // A file named like a zip is a built-in format's, damaged or not: never given away.
        let given = packers.clone().position(|(id, matching)| {
            id == word && matching.max_size.is_none_or(|max| size <= max)
        });
        if given.is_some() && !opens_on_enter(name) {
            return given;
        }
    }
    packers.position(|(_, matching)| matching.matches(name, head, size))
}

#[cfg(test)]
#[path = "choice_tests.rs"]
mod tests;
