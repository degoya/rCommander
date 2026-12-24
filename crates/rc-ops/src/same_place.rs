//! Whether a moved entry and its target are one and the same (RC-120-87). Two paths, or two
//! backends, can lead to one folder: a linked folder, a network drive and its UNC path, two
//! connections to one server, this machine's disk and an SFTP server on it. A move that replaced
//! the file there would then remove it as its source, and the file would be gone.
//!
//! Paths cannot tell, and backends share no identity of a file. So the folders are asked: an
//! empty file with a name of its own is made in the target's folder through the target's
//! backend, looked for in the source's folder through the source's, and removed again. It is
//! seen exactly when both are one folder - whatever the two files' sizes, times or contents
//! are, so two different files that look alike are never taken for one. In one folder two names
//! are one entry when they are equal, or when the folder does not list them both (case that does
//! not count, another spelling).
//!
//! It is asked only where a move would remove something: the target existed and is replaced by a
//! copy, or by a rename that has to remove it first; or a folder is merged into one. The answer
//! holds for the pair of folders for [`FRESH`], so a folder of small files is asked about once,
//! and a long copy again before its source goes. A copy removes no source and is not asked about.

use std::{
    ffi::OsStr,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use rc_vfs::{BackendId, VfsError, VfsPath, WriteMode};
use tokio::io::AsyncWriteExt as _;

use crate::{
    OpsError,
    copy::Moved,
    copy_dirs::DirOutcome,
    links::Mark,
    queue::same_files,
    resume::Placement,
    runner::{Runner, Step, Stop, attempt},
    staging::{remove_leftover, replace_by_removing},
    temp_name::probe_name,
    walk::Item,
};

/// How long the answer for a pair of folders holds.
const FRESH: Duration = Duration::from_secs(5);

/// The last pair of folders asked about, and the answer.
pub(crate) struct SeenFolders {
    from: PathBuf,
    to: PathBuf,
    same: bool,
    at: Instant,
}

/// Whether no other backend leads to the files of `backend`: a device, the inside of an archive,
/// a file-system plugin's one tree. Two connections of a plugin may reach one storage.
fn stands_alone(backend: &BackendId) -> bool {
    matches!(
        backend,
        BackendId::Device { .. }
            | BackendId::Archive { .. }
            | BackendId::Plugin {
                connection_id: None,
                ..
            }
    )
}

impl Runner {
    /// Copies or renames `item` to its place. A copy that replaces the target of a move
    /// (`moving`) is refused first where the target is the source itself.
    pub(crate) async fn copy_placed(
        &mut self,
        item: &Item,
        placement: &Placement,
        moving: bool,
    ) -> Result<Moved, Step> {
        let replaces = moving && placement.mode == WriteMode::Truncate;
        if replaces && !self.rename_ok {
            self.apart(item, &placement.dest).await?;
        }
        let moved = if self.resumable {
            self.copy_resuming(item, placement).await?
        } else if self.starts_over() {
            self.copy_starting_over(item, placement).await?
        } else {
            self.copy_one(item, &placement.dest, placement.mode).await?
        };
        // Renaming a file onto itself over a linked folder succeeds and does nothing: the source
        // is still there. Looked at on this machine's disks only, where it costs no request.
        if replaces
            && moved == Moved::Renamed
            && self.src_id == BackendId::Local
            && self.src.stat(&item.path).await.is_ok()
        {
            return Err(same_location(item));
        }
        Ok(moved)
    }

    /// Renames the moved `item` onto the file `dest` within one backend. A backend whose rename
    /// does not replace has the old target removed first - never when it is the source itself,
    /// reached over a linked folder.
    pub(crate) async fn rename_over(
        &mut self,
        item: &Item,
        dest: &Path,
    ) -> Result<rc_vfs::Result<()>, Step> {
        if let (Some(versions), Some(version)) = (
            self.src.versions(),
            self.replaced(dest, WriteMode::Truncate),
        ) {
            let renamed = versions.rename_onto_version(&item.path, dest, version);
            return Ok(renamed.await);
        }
        match self.src.rename_replacing(&item.path, dest).await {
            Err(VfsError::AlreadyExists { .. }) => {}
            renamed => return Ok(renamed),
        }
        self.apart(item, dest).await?;
        Ok(replace_by_removing(self.src.as_ref(), &item.path, dest)
            .await
            .map_err(|unreplaced| unreplaced.error))
    }

    /// Whether the source of the moved `item` may go now that its copy is at `placement`: the
    /// copy did not replace the source itself, and it is durable.
    pub(crate) async fn may_remove(
        &mut self,
        item: &Item,
        source: &VfsPath,
        placement: &Placement,
    ) -> Result<bool, Stop> {
        // Under a free name nothing was replaced.
        if placement.mode == WriteMode::Truncate
            && attempt!(self, source, self.apart(item, &placement.dest).await).is_none()
        {
            return Ok(false);
        }
        self.sync_target(&placement.dest).await
    }

    /// The folder `item` meets one at `to`: they are merged, unless a move would merge the
    /// folder into itself and then remove it as emptied, or a link walked into would be removed
    /// as the source of itself.
    pub(crate) async fn merged(
        &mut self,
        item: &Item,
        to: &Path,
        mark: Mark,
    ) -> Result<DirOutcome, Step> {
        let same = if !self.moving || mark.below {
            false
        } else if mark.link {
            // The folder the link leads to may well be the target: only the link itself goes.
            self.same_entry(&item.path, to).await?
        } else {
            self.same_folder(&item.path, to).await?
        };
        if same {
            Err(same_location(item))
        } else {
            Ok(DirOutcome::Merged)
        }
    }

    /// `same_location` when `dest` is `item` itself.
    pub(crate) async fn apart(&mut self, item: &Item, dest: &Path) -> Result<(), Step> {
        if self.same_entry(&item.path, dest).await? {
            Err(same_location(item))
        } else {
            Ok(())
        }
    }

    /// Whether `from` on the source's backend and `to` on the target's are one entry.
    async fn same_entry(&mut self, from: &Path, to: &Path) -> Result<bool, Step> {
        let (Some(from_dir), Some(from_name)) = (from.parent(), from.file_name()) else {
            return Ok(false);
        };
        let (Some(to_dir), Some(to_name)) = (to.parent(), to.file_name()) else {
            return Ok(false);
        };
        if !self.same_folder(from_dir, to_dir).await? {
            return Ok(false);
        }
        if from_name == to_name {
            return Ok(true);
        }
        let listed = self.dst.list(to_dir).await?;
        let lists = |name: &OsStr| listed.iter().any(|entry| OsStr::new(&entry.name) == name);
        if lists(from_name) && lists(to_name) {
            return Ok(false);
        }
        // One of them is not listed as it is spelled: another spelling of the other, or nothing.
        match self.dst.stat(to).await {
            Ok(_) => Ok(true),
            Err(VfsError::NotFound { .. }) => Ok(false),
            Err(error) => Err(error.into()),
        }
    }

    /// Whether `from` on the source's backend and `to` on the target's are one folder.
    async fn same_folder(&mut self, from: &Path, to: &Path) -> Result<bool, Step> {
        let Some(dst_id) = &self.dst_id else {
            return Ok(false);
        };
        if same_files(&self.src_id, dst_id) && from == to {
            return Ok(true);
        }
        if stands_alone(&self.src_id) || stands_alone(dst_id) {
            return Ok(false);
        }
        if let Some(seen) = &self.folders
            && seen.from == from
            && seen.to == to
            && seen.at.elapsed() < FRESH
        {
            return Ok(seen.same);
        }
        let same = self.seen_through_both(from, to).await?;
        self.folders = Some(SeenFolders {
            from: from.to_path_buf(),
            to: to.to_path_buf(),
            same,
            at: Instant::now(),
        });
        Ok(same)
    }

    /// Whether an empty file made in `to` shows up in `from`. A target that takes no such file
    /// takes no part file either: its refusal is the moved file's failure.
    async fn seen_through_both(&self, from: &Path, to: &Path) -> Result<bool, Step> {
        let name = probe_name();
        let made = to.join(&name);
        let mut writer = self.dst.open_write(&made, WriteMode::CreateNew).await?;
        let closed = writer.shutdown().await;
        drop(writer);
        let looked_for = from.join(&name);
        let seen = match closed {
            Ok(()) => self.src.stat(&looked_for).await,
            Err(error) => Err(VfsError::from_io(error, &made)),
        };
        remove_leftover(self.dst.as_ref(), &made).await;
        match seen {
            Ok(_) => Ok(true),
            Err(VfsError::NotFound { .. }) => Ok(false),
            Err(error) => Err(error.into()),
        }
    }
}

fn same_location(item: &Item) -> Step {
    OpsError::SameLocation {
        path: item.path.clone(),
    }
    .into()
}
