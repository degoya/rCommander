//! The recycle bin on Windows, through the `trash` crate (the decision is in `trash.rs`).

use std::path::Path;

use crate::OpsError;

/// Moves `path` into the recycle bin, refusing network paths, whose "recycle bin" would delete
/// permanently without a word. A link or a junction goes there itself, never what it points to:
/// only its parent is canonicalised (to tell a mapped drive's share), as the crate does.
pub(super) fn trash(path: &Path) -> Result<(), OpsError> {
    let long = rc_vfs::long_path(path);
    std::fs::symlink_metadata(&long).map_err(|error| OpsError::from_io(error, path))?;
    let real = match (long.parent(), long.file_name()) {
        (Some(parent), Some(name)) => std::fs::canonicalize(parent).map(|dir| dir.join(name)),
        // A drive's root is no link.
        _ => std::fs::canonicalize(&long),
    }
    .map_err(|error| OpsError::from_io(error, path))?;
    if super::on_network(&real) {
        return Err(OpsError::TrashUnavailable {
            path: path.to_path_buf(),
        });
    }
    ::trash::delete(&real).map_err(|error| OpsError::TrashFailed {
        path: path.to_path_buf(),
        reason: error.to_string(),
    })
}
