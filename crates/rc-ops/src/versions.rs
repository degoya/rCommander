//! One version of a file from its first byte to its removal (RC-130-13), on a backend that tells
//! versions apart ([`rc_vfs::FileVersions`]): a tree whose plugin does. Elsewhere nothing here asks
//! for anything, and files go by their size and time.
//!
//! - **A source** is asked for its version once, before it is opened; every read of it names that
//!   version, and a move removes the source only while it is still that one - it stays, and the
//!   file is listed with `plugin_file_changed`, when it was replaced meanwhile. A copy that a lost
//!   connection broke off goes on only with the version it began with, else from the start.
//! - **A target** is asked for its version once it is to be overwritten, and looked at again: it has
//!   to be of the size and time it was decided about. Another one there, or none, by the time the
//!   new file takes the name is a conflict of its own, asked about again.
//! - **A file under the target's own name** is never removed after a failure unless the backend knows
//!   no version of it: which one is there nobody can tell then, ours or another program's.
//!
//! What is left to size and time: a restored job's file, a file replaced within the second it was
//! written in and before the decision, and a file whose backend answers no version. A part file of an
//! earlier copy says nothing of the version it was read from: its length and tail are compared
//! (`resume.rs`), before a move all of it (`part_origin.rs`).

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::SystemTime,
};

use rc_vfs::{Entry, FileVersion, FileVersions, ReadStream, Vfs, VfsError, WriteMode, WriteStream};

use crate::{
    OpsError,
    recover::LockOrRecover as _,
    runner::{Runner, Step, Stop, attempt},
    staging::{Unsettled, remove_leftover},
    walk::Item,
};

/// The versions of the sources a job read. Shared with the blocking side of a pack, which reads
/// them there.
#[derive(Debug, Clone, Default)]
pub(crate) struct SourceVersions(Arc<Mutex<HashMap<PathBuf, Option<FileVersion>>>>);

impl SourceVersions {
    /// Drops what is known of every source.
    pub(crate) fn clear(&self) {
        self.0.lock_or_recover("versions").clear();
    }

    /// Drops what is known of `items`, which are about to be read anew.
    pub(crate) fn forget(&self, items: &[Item]) {
        let mut known = self.0.lock_or_recover("versions");
        for item in items {
            known.remove(&item.path);
        }
    }

    fn get(&self, path: &Path) -> Option<Option<FileVersion>> {
        self.0.lock_or_recover("versions").get(path).cloned()
    }

    fn note(&self, path: &Path, version: Option<FileVersion>) {
        let mut known = self.0.lock_or_recover("versions");
        known.insert(path.to_path_buf(), version);
    }

    /// The version of `path` known since it was first asked for, which is now where it never was.
    pub(crate) async fn known(
        &self,
        versions: &dyn FileVersions,
        path: &Path,
    ) -> rc_vfs::Result<Option<FileVersion>> {
        if let Some(known) = self.get(path) {
            return Ok(known);
        }
        let now = versions.version(path).await?;
        self.note(path, now.clone());
        Ok(now)
    }

    /// `path` from `offset`: of the version known since it was first opened, which is asked for
    /// then.
    pub(crate) async fn open(
        &self,
        vfs: &dyn Vfs,
        path: &Path,
        offset: u64,
    ) -> rc_vfs::Result<ReadStream> {
        if let Some(versions) = vfs.versions() {
            let version = self.known(versions, path).await?;
            return versions
                .open_read_version(path, offset, version.as_ref())
                .await;
        }
        match offset {
            0 => vfs.open_read(path).await,
            offset => vfs.open_read_at(path, offset).await,
        }
    }
}

/// The file at a path that the job was told to replace.
#[derive(Debug)]
pub(crate) struct Replaces {
    path: PathBuf,
    size: u64,
    modified: Option<SystemTime>,
    /// `None` where the target knows no versions.
    pub(crate) version: Option<FileVersion>,
}

impl Replaces {
    fn new(path: &Path, shown: &Entry, version: Option<FileVersion>) -> Self {
        Self {
            path: path.to_path_buf(),
            size: shown.size,
            modified: shown.modified,
            version,
        }
    }

    /// Whether `now` is a file of the same size and time.
    pub(crate) fn looks_like(&self, now: &Entry) -> bool {
        !now.is_dir_like() && (now.size, now.modified) == (self.size, self.modified)
    }
}

/// What is at a target that is to be overwritten.
pub(crate) enum Met {
    /// The file decided about.
    Same,
    /// This one.
    Another(Box<Entry>),
    Gone,
}

/// What became of the bytes written under a target's own name when the copy failed.
#[derive(Debug, Default)]
pub(crate) enum Ending {
    /// They are there, as far as they came.
    #[default]
    Written,
    /// All of them were handed over. Unless the target answered, nobody knows whether they are there.
    Whole,
    /// None was handed over.
    Unsent,
    /// The target refused the file as it was closed.
    Refused(VfsError),
}

impl Runner {
    /// Asks for the version of the source `item` as its copy begins or goes on; whether it is the
    /// one an earlier try of this copy read. The versions of other files are done with.
    pub(crate) async fn same_source(&self, item: &Item) -> Result<bool, Step> {
        let Some(versions) = self.src.versions() else {
            return Ok(true);
        };
        let before = self.sources.get(&item.path);
        let now = versions.version(&item.path).await?;
        let same = before.is_none_or(|before| before == now);
        self.sources.clear();
        self.sources.note(&item.path, now);
        Ok(same)
    }

    /// The source `path` from `offset`, of the version its copy began with.
    pub(crate) async fn open_source(&self, path: &Path, offset: u64) -> rc_vfs::Result<ReadStream> {
        self.sources.open(self.src.as_ref(), path, offset).await
    }

    /// Whether the version of the source `path` that was read is known: [`Runner::remove_read`]
    /// removes only that one then.
    pub(crate) fn version_known(&self, path: &Path) -> bool {
        self.src.versions().is_some() && self.sources.get(path).flatten().is_some()
    }

    /// Removes the source `path` of a move once its contents are where they go: only the version
    /// that was read, where one is known.
    pub(crate) async fn remove_read(&self, path: &Path) -> rc_vfs::Result<()> {
        match (self.src.versions(), self.sources.get(path).flatten()) {
            (Some(versions), Some(version)) => versions.remove_version(path, &version).await,
            _ => self.src.remove_file(path).await,
        }
    }

    /// Removes a moved file's source; a refusal is a failure of the file.
    pub(crate) async fn remove_source(
        &mut self,
        item: &Item,
        source: &rc_vfs::VfsPath,
    ) -> Result<(), Stop> {
        let _removed = attempt!(
            self,
            source,
            self.remove_read(&item.path).await.map_err(Step::from)
        );
        Ok(())
    }

    /// Remembers the version of the file at `path` for the write that replaces it, now that this was
    /// decided of the file `shown`. The version is asked for before the look that compares the two: a
    /// file replaced between them is not taken for the one decided about.
    pub(crate) async fn agree(&mut self, path: &Path, shown: &Entry) -> Result<Met, Step> {
        self.replaces = Some(Replaces::new(path, shown, None));
        let Some(versions) = self.dst.versions() else {
            return Ok(Met::Same);
        };
        let version = match versions.version(path).await {
            Ok(Some(version)) => version,
            Ok(None) => return Ok(Met::Same),
            Err(VfsError::NotFound { .. }) => return Ok(Met::Gone),
            Err(error) => return Err(error.into()),
        };
        let now = match self.dst.stat(path).await {
            Ok(now) => now,
            Err(VfsError::NotFound { .. }) => return Ok(Met::Gone),
            Err(error) => return Err(error.into()),
        };
        if now.is_dir_like() || (now.size, now.modified) != (shown.size, shown.modified) {
            return Ok(Met::Another(Box::new(now)));
        }
        self.replaces = Some(Replaces::new(path, shown, Some(version)));
        Ok(Met::Same)
    }

    /// Whether the target keeps a file of `size` first and hands it over as it is closed: a plugin's
    /// tree that was not told the size ([`Runner::size_first`]).
    pub(crate) fn kept_first(&self, size: Option<u64>) -> bool {
        size.is_none() && self.dst.tree_features().is_some()
    }

    /// Removes what the copy that failed with `step` left under the target's own name `dest`, where
    /// it was written in place (`mode`). Not the file that was there before, and on a tree that
    /// tells versions apart nothing at all: no answer says which version our write made, so a file
    /// there may be another program's by now, and is left to the person with the job's failure.
    pub(crate) async fn clear_target(&mut self, dest: &Path, mode: WriteMode, step: &Step) {
        let in_tree = self.dst.tree_features().is_some();
        // A copy that failed its check was written whole: the old file is gone.
        if !matches!(step, Step::Fail(OpsError::VerifyFailed { .. })) {
            let untouched = self.writes_whole() && (in_tree || mode == WriteMode::Truncate);
            let refused = match &self.ending {
                Ending::Written | Ending::Whole => false,
                Ending::Unsent => true,
                Ending::Refused(error) => in_tree && self.taken(dest, mode, error).await,
            };
            if untouched || refused {
                return;
            }
        }
        if let Some(versions) = self.dst.versions() {
            match versions.version(dest).await {
                Ok(None) => {}
                Err(VfsError::NotFound { .. }) => return,
                Ok(Some(_)) | Err(_) => {
                    tracing::warn!(
                        path = %dest.display(),
                        "a copy failed, and the file under its name stays: it may be another's"
                    );
                    return;
                }
            }
        }
        remove_leftover(self.dst.as_ref(), dest).await;
    }

    /// The version of `dest` the job was told to replace; `None` for a new file and where none is
    /// known.
    pub(crate) fn replaced(&self, dest: &Path, mode: WriteMode) -> Option<&FileVersion> {
        let replaces = self.agreed(dest).filter(|_| mode == WriteMode::Truncate)?;
        replaces.version.as_ref()
    }

    /// The file at `dest` the job was told to replace.
    pub(crate) fn agreed(&self, dest: &Path) -> Option<&Replaces> {
        let replaces = self.replaces.as_ref();
        replaces.filter(|replaces| replaces.path == dest)
    }

    /// `path` opened to be written in place, over the version agreed to where there is one.
    pub(crate) async fn open_target(
        &self,
        path: &Path,
        mode: WriteMode,
        size: Option<u64>,
    ) -> rc_vfs::Result<WriteStream> {
        match (self.dst.versions(), self.replaced(path, mode), size) {
            (Some(versions), Some(version), size) => {
                versions.open_write_version(path, version, size).await
            }
            (_, _, Some(size)) => self.dst.open_write_sized(path, mode, size).await,
            (_, _, None) => self.dst.open_write(path, mode).await,
        }
    }

    /// Whether `error`, the target's answer to a file taking the name `dest`, says that what is
    /// there is not what was decided about: a file under a free name, another version than the one
    /// to replace, or none any more.
    pub(crate) async fn taken(&self, dest: &Path, mode: WriteMode, error: &VfsError) -> bool {
        match error {
            VfsError::AlreadyExists { .. } => mode == WriteMode::CreateNew,
            _ if self.replaced(dest, mode).is_none() => false,
            VfsError::NotFound { .. } => {
                matches!(self.dst.stat(dest).await, Err(VfsError::NotFound { .. }))
            }
            error => error.is_file_changed(),
        }
    }

    /// Gives the complete `part` the name of `version` of `dest`. Where that is not there any more
    /// the part goes, as the file is asked about again and copied anew.
    pub(crate) async fn settle_onto(
        &mut self,
        part: &Path,
        dest: &Path,
        version: &FileVersion,
    ) -> Result<(), Box<Unsettled>> {
        let renamed = match self.dst.versions() {
            Some(versions) => versions.rename_onto_version(part, dest, version).await,
            None => self.dst.rename_replacing(part, dest).await,
        };
        let Err(error) = renamed else {
            return Ok(());
        };
        let taken = self.taken(dest, WriteMode::Truncate, &error).await;
        if taken {
            remove_leftover(self.dst.as_ref(), part).await;
        }
        Err(Box::new(Unsettled {
            step: self.target_refused(error, dest),
            keep_part: false,
            taken,
        }))
    }
}
