//! Files a sync client (OneDrive and the like) lists but keeps in the cloud: reading one brings
//! it here, which nobody asked for by looking at a folder (RC-120-42).

use std::{fs::Metadata, path::Path};

/// `FILE_ATTRIBUTE_OFFLINE`, `FILE_ATTRIBUTE_RECALL_ON_OPEN` and
/// `FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS`.
#[cfg(any(windows, test))]
const RECALLED: u32 = 0x1000 | 0x4_0000 | 0x40_0000;

/// Whether a file with the Windows attributes `flags` is fetched when it is read.
#[cfg(any(windows, test))]
const fn recalled(flags: u32) -> bool {
    flags & RECALLED != 0
}

/// Whether reading the local file at `path` would fetch it from elsewhere first. Asks for its
/// attributes only, which fetches nothing; blocking. `false` where it cannot be told.
#[must_use]
#[cfg(windows)]
pub fn only_in_cloud(path: &Path) -> bool {
    use std::os::windows::fs::MetadataExt as _;
    std::fs::symlink_metadata(crate::long_path(path))
        .is_ok_and(|meta| recalled(meta.file_attributes()))
}

/// Whether reading the local file at `path` would fetch it from elsewhere first: known on Windows
/// alone.
#[must_use]
#[cfg(not(windows))]
pub fn only_in_cloud(_path: &Path) -> bool {
    false
}

/// Whether the entry `meta` describes is fetched when it is read - a folder when it is listed -,
/// from its not-followed metadata, which fetches nothing (RC-130-62).
#[cfg(windows)]
pub(super) fn fetched_when_read(meta: &Metadata) -> bool {
    use std::os::windows::fs::MetadataExt as _;
    recalled(meta.file_attributes())
}

/// As on Windows: macOS marks a file or folder whose contents are not here as dataless.
#[cfg(target_os = "macos")]
pub(super) fn fetched_when_read(meta: &Metadata) -> bool {
    use std::os::macos::fs::MetadataExt as _;
    /// `SF_DATALESS` of `<sys/stat.h>`.
    const DATALESS: u32 = 0x4000_0000;
    meta.st_flags() & DATALESS != 0
}

/// Nothing marks such a file here.
#[cfg(not(any(windows, target_os = "macos")))]
pub(super) fn fetched_when_read(_meta: &Metadata) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_three_marks_of_a_file_kept_elsewhere() {
        // FILE_ATTRIBUTE_ARCHIVE with OFFLINE, RECALL_ON_OPEN, RECALL_ON_DATA_ACCESS.
        for flags in [0x1020, 0x4_0020, 0x40_0020] {
            assert!(recalled(flags), "{flags:#x}");
        }
        // Archive, read-only and hidden, a pinned file that is here, a compressed one.
        for flags in [0x20, 0x3, 0x8_0020, 0x820] {
            assert!(!recalled(flags), "{flags:#x}");
        }
    }

    #[test]
    fn an_ordinary_file_is_here() {
        let file = tempfile::NamedTempFile::new().expect("temp file");
        assert!(!only_in_cloud(file.path()));
        let meta = std::fs::symlink_metadata(file.path()).expect("metadata");
        assert!(!fetched_when_read(&meta));
        assert!(!only_in_cloud(&file.path().join("missing")));
    }
}
