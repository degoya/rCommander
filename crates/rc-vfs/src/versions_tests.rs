use std::path::PathBuf;

use super::{FILE_CHANGED, FileVersion};
use crate::{MemoryFs, Vfs, VfsError};

#[test]
fn a_version_is_compared_and_never_shown() {
    let version = FileVersion::new("\"0123456789abcdef\"");
    assert_eq!(version, FileVersion::new("\"0123456789abcdef\""));
    assert_ne!(version, FileVersion::new("\"0123456789abcdeF\""));
    assert_eq!(format!("{version:?}"), "FileVersion(..)");
    assert_eq!(format!("{:#?}", Some(&version)).matches("0123").count(), 0);
}

#[test]
fn a_changed_file_is_told_by_its_code() {
    let error = |code| VfsError::Plugin {
        path: PathBuf::from("/a"),
        code,
        said: None,
    };
    assert!(error(FILE_CHANGED).is_file_changed());
    assert!(!error("plugin_failed").is_file_changed());
}

#[test]
fn a_backend_of_rcommanders_own_knows_no_versions() {
    assert!(MemoryFs::new().versions().is_none());
}
