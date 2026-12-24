//! What the walk makes of a directory or a file it cannot read (RC-130-26): left alone where only
//! that one is concerned, the end of the comparison where nothing else would answer either.

use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

use rc_vfs::VfsError;

use super::{PairState, SyncRow};
use crate::EngineError;

/// Marks every directory with something below it that was not compared as partial.
pub(super) fn mark_partial(rows: &mut [SyncRow]) {
    let above: HashSet<PathBuf> = rows
        .iter()
        .filter(|row| row.state == PairState::NotCompared)
        .flat_map(|row| row.path.ancestors().skip(1))
        .map(Path::to_path_buf)
        .collect();
    for row in rows.iter_mut().filter(|row| above.contains(&row.path)) {
        row.partial = true;
    }
}

/// What a directory or a file that cannot be read means for the walk: `Ok`, it is left alone and
/// the walk goes on; an error that would meet everything else too - a server or a drive that no
/// longer answers - or a cancel ends it.
pub(super) fn unreadable(error: EngineError) -> Result<(), EngineError> {
    match error {
        EngineError::Vfs(error)
            if !matches!(
                error,
                VfsError::Cancelled { .. } | VfsError::DeviceUnavailable { .. }
            ) && !rc_ops::is_backend_lost(&error) =>
        {
            Ok(())
        }
        error => Err(error),
    }
}
