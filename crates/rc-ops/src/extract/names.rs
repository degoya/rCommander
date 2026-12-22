//! The folder of its own an archive unpacks into, and the entries read in one walk.

use std::path::Path;

use rc_vfs::ArchiveFormat;

use super::Planned;
use crate::runner::Runner;

/// The folder an archive unpacks into with `own_folder`: its name without the archive endings
/// (`site.tar.gz` gives `site`).
pub(super) fn folder_name(file: &str) -> String {
    const ENDINGS: &[&str] = &[
        ".gz", ".xz", ".bz2", ".zst", ".tgz", ".txz", ".tbz2", ".tzst", ".tar", ".zip", ".7z",
    ];
    let mut name = file;
    while let Some(stem) = ENDINGS.iter().find_map(|ending| {
        let cut = name.len().checked_sub(ending.len())?;
        let (stem, tail) = (name.get(..cut)?, name.get(cut..)?);
        tail.eq_ignore_ascii_case(ending).then_some(stem)
    }) {
        if stem.is_empty() {
            break;
        }
        name = stem;
    }
    name.to_owned()
}

/// `file` without `ending`; whole when nothing else would be left.
fn without_ending(file: &str, ending: &str) -> Option<String> {
    let cut = file.len().checked_sub(ending.len() + 1)?;
    let (stem, tail) = (file.get(..cut)?, file.get(cut..)?.strip_prefix('.')?);
    (!stem.is_empty() && tail.eq_ignore_ascii_case(ending)).then(|| stem.to_owned())
}

/// The positions of the files that will be unpacked, for an archive that is walked once for all
/// of them (a packer plugin's sequential one, RC-120-40). Encrypted ones are read one by one.
pub(super) fn in_one_walk(entries: &[Planned]) -> Vec<u64> {
    entries
        .iter()
        .filter(|planned| planned.refused.is_none() && !planned.encrypted)
        .filter(|planned| planned.item.is_file())
        .filter_map(|planned| planned.position)
        .collect()
}

impl Runner {
    /// The folder `file`, an archive of `format`, unpacks into with `own_folder`: a plugin's
    /// format drops the ending of its manifest (RC-120-40).
    pub(super) async fn own_folder_name(&self, file: &str, format: ArchiveFormat) -> String {
        if let ArchiveFormat::Plugin { format } = format {
            let ending = self
                .packer(format, Path::new(file))
                .await
                .map_or_else(|_| format.as_str().to_owned(), |info| info.extension);
            if let Some(stem) = without_ending(file, &ending) {
                return stem;
            }
        }
        folder_name(file)
    }
}

#[cfg(test)]
#[path = "names_tests.rs"]
mod tests;
