//! A complete archive takes its target's name - and, with "overwrite", which archive it was allowed
//! to replace ([`PackTargets`], RC-130-28).

use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
};

use rc_vfs::{
    ArchiveStamp, BackendId, LocalFs, Vfs, VfsError, VfsPath, case_sensitive_at, long_path,
};

use super::{PackSettings, own_archive};
use crate::{OpsError, queue::fold, runner::Runner};

/// The archives a pack with "overwrite" may replace, as they were when it was submitted: what
/// changes one while the job waits, another job that moves files into it above all, is not what
/// was agreed to go. An archive not noted counts as it is when the job begins.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PackTargets(HashMap<PathBuf, Option<ArchiveStamp>>);

impl PackTargets {
    /// Looks at what a pack of `sources` into `target` would replace now; nothing without
    /// "overwrite". `ending` is the one of the settings' format, for `each_own_archive`.
    pub async fn now(
        sources: &[VfsPath],
        target: &VfsPath,
        settings: &PackSettings,
        ending: &str,
    ) -> Self {
        let mut noted = HashMap::new();
        // Another backend is refused when the job is submitted.
        if !settings.overwrite || target.backend != BackendId::Local {
            return Self(noted);
        }
        if !settings.each_own_archive {
            noted.insert(target.path.clone(), state(&target.path).await);
            return Self(noted);
        }
        for name in sources.iter().filter_map(|source| source.path.file_name()) {
            // A refused name gets no archive.
            if let Ok(dest) = own_archive(&target.path, &name.to_string_lossy(), ending) {
                let there = state(&dest).await;
                noted.insert(dest, there);
            }
        }
        Self(noted)
    }

    /// The archive at `dest` that may be replaced; `None` for none.
    pub(super) async fn at(&self, dest: &Path) -> Option<ArchiveStamp> {
        match self.0.get(dest) {
            Some(noted) => *noted,
            None => state(dest).await,
        }
    }
}

/// Refuses "each into an archive of its own" where two `sources` of one name, from two folders
/// (search results), would get the same archive in `target` (RC-130-51). `case_sensitive` is the
/// target's backend's word, its path may overrule it.
pub(crate) fn check_own_archives(
    sources: &[VfsPath],
    target: &VfsPath,
    settings: &PackSettings,
    case_sensitive: bool,
) -> Result<(), OpsError> {
    if !settings.each_own_archive {
        return Ok(());
    }
    let case_sensitive = case_sensitive_at(case_sensitive, &target.path);
    let mut taken = HashSet::with_capacity(sources.len());
    for name in sources.iter().filter_map(|source| source.path.file_name()) {
        if !taken.insert(fold(Path::new(name), case_sensitive)) {
            return Err(OpsError::SameArchiveName {
                path: target.path.join(name),
            });
        }
    }
    Ok(())
}

impl Runner {
    /// [`place`], once no other job changes an archive of that name (RC-130-28); with `overwrite`
    /// only while the archive there is still `begun`.
    pub(super) async fn take_name(
        &self,
        temp: &Path,
        dest: &Path,
        overwrite: bool,
        begun: Option<ArchiveStamp>,
    ) -> Result<(), OpsError> {
        let turns = self.live.archive_turns();
        let turn = self.job.control.or_cancel(turns.take(dest)).await;
        let _turn = turn.map_err(|_| VfsError::Cancelled {
            path: dest.to_path_buf(),
        })?;
        if overwrite && state(dest).await != begun {
            return Err(OpsError::ArchiveChanged {
                path: dest.to_path_buf(),
            });
        }
        place(temp, dest, overwrite).await
    }
}

/// The size and time of the file at `path`; `None` where there is none to look at.
async fn state(path: &Path) -> Option<ArchiveStamp> {
    let found = tokio::fs::metadata(long_path(path)).await.ok()?;
    Some(ArchiveStamp {
        size: found.len(),
        modified: found.modified().ok(),
    })
}

/// The complete archive `temp` under its target's name `dest`: replacing what is there with
/// `overwrite`, else never - an archive that took the name since the look before the packing
/// stays, and the pack fails with `already_exists` (RC-080-70).
async fn place(temp: &Path, dest: &Path, overwrite: bool) -> Result<(), OpsError> {
    if overwrite {
        tokio::fs::rename(long_path(temp), long_path(dest))
            .await
            .map_err(|error| OpsError::from_io(error, dest))
    } else {
        LocalFs::new()
            .rename_no_replace(temp, dest)
            .await
            .map_err(OpsError::from)
    }
}
