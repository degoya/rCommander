//! Where a check reads: this computer, a server, a plugin's drive or the inside of an archive, and
//! what it does when a server's connection breaks.
//!
//! A break is met as a transfer's is: a growing wait, the connection opened again, the file from its
//! start. Nobody is asked and nothing pauses; a file whose retries are spent is `unreadable`, and
//! after two such files in a row the rest is not tried, so a server that is gone costs no wait per
//! file.

use std::{path::Path, sync::Arc};

use rc_vfs::{ARCHIVE_SESSION_HOLD, ArchiveFormat, ArchiveFs, BackendId, Vfs, VfsError, VfsPath};

use crate::{
    resume::is_backend_lost,
    runner::{Runner, Stop},
    servers::{Opened, reopened},
};

/// The file system a file is read on.
pub(super) struct Place {
    pub(super) id: BackendId,
    pub(super) vfs: Arc<dyn Vfs>,
}

impl Place {
    pub(super) fn path(&self, path: &Path) -> VfsPath {
        VfsPath {
            backend: self.id.clone(),
            path: path.to_path_buf(),
        }
    }

    /// Whether a size of 0 may stand for one the drive does not know. An archive's list states
    /// every size.
    pub(super) fn may_not_know_sizes(&self) -> bool {
        self.id.is_server() || self.id.is_plugin() || matches!(self.id, BackendId::Device { .. })
    }
}

/// How the connection to the files' server is doing.
#[derive(Default)]
pub(super) struct Link {
    /// The last file's retries were spent.
    suspect: bool,
    /// Those of the next one too: nothing more is read.
    pub(super) gone: bool,
}

impl Link {
    pub(super) fn holds(&mut self) {
        self.suspect = false;
    }
}

/// The backend the files really lie on: that of the archive file for the inside of an archive.
pub(crate) fn base(id: &BackendId) -> &BackendId {
    match id {
        BackendId::Archive { outer, .. } => base(&outer.backend),
        other => other,
    }
}

impl Runner {
    /// Whether the files come over a network: from a server or a plugin's drive.
    pub(super) fn is_far(&self) -> bool {
        let base = base(&self.src_id);
        base.is_server() || base.is_plugin()
    }

    /// The marked files' own file system.
    pub(super) fn src_place(&self) -> Place {
        Place {
            id: self.src_id.clone(),
            vfs: Arc::clone(&self.src),
        }
    }

    /// The archive file `path` of `outer`, a file system on `id`, opened for reading entry after
    /// entry within the limits set.
    pub(super) fn archive_on(
        &self,
        outer: &Arc<dyn Vfs>,
        id: &BackendId,
        path: &Path,
        format: ArchiveFormat,
    ) -> Arc<ArchiveFs> {
        let settings = self.archive.for_outer(id);
        let fs = ArchiveFs::new(Arc::clone(outer), path, format, settings);
        Arc::new(fs.holding_stamp(ARCHIVE_SESSION_HOLD))
    }

    /// The archive the marked files lie in, opened as the job's source; `None` for files in no
    /// archive. The queue hands over the file system the archive file lies on.
    pub(super) fn enter_marked_archive(&mut self) -> Option<Arc<ArchiveFs>> {
        let BackendId::Archive { outer, format } = self.src_id.clone() else {
            return None;
        };
        let fs = self.archive_on(&self.dst, &outer.backend, &outer.path, format);
        self.src = Arc::clone(&fs) as Arc<dyn Vfs>;
        Some(fs)
    }

    /// Whether to try again after `error`: only what lies on a server or a plugin's drive and only
    /// after a break. Waits, and opens the connection again.
    pub(super) async fn again(
        &mut self,
        link: &mut Link,
        retries: &mut u32,
        error: &VfsError,
    ) -> Result<bool, Stop> {
        if link.gone || !self.is_far() || !is_backend_lost(error) {
            return Ok(false);
        }
        if *retries >= self.retry.attempts {
            link.gone = std::mem::replace(&mut link.suspect, true);
            return Ok(false);
        }
        let wait = self.retry.wait(*retries);
        *retries += 1;
        self.job.control.or_cancel(tokio::time::sleep(wait)).await?;
        self.checkpoint().await?;
        self.open_again().await?;
        Ok(true)
    }

    /// The source over a connection opened again; one that cannot be had leaves it as it is.
    async fn open_again(&mut self) -> Result<(), Stop> {
        let BackendId::Archive { outer, .. } = self.src_id.clone() else {
            return self.reconnect().await.map(|_| ());
        };
        let Some(hook) = self.reconnect.clone().filter(|_| outer.backend.is_server()) else {
            return Ok(());
        };
        let began = self.servers.target.clone();
        let opened = reopened(hook.as_ref(), &outer.backend, began.as_deref());
        if let Opened::Again(vfs) = self.job.control.or_cancel(opened).await?? {
            self.dst = self.way.target(vfs);
            self.enter_marked_archive();
        }
        Ok(())
    }

    /// `place` over the source as it is now, after [`Runner::again`].
    pub(super) fn place_again(&self, place: &Place) -> Place {
        match &place.id {
            BackendId::Archive { outer, format } if place.id != self.src_id => {
                let fs = self.archive_on(&self.src, &self.src_id, &outer.path, *format);
                Place {
                    id: place.id.clone(),
                    vfs: fs,
                }
            }
            _ => self.src_place(),
        }
    }

    /// Looks at the marked entry `path`, again after a break.
    pub(super) async fn look_at(
        &mut self,
        link: &mut Link,
        path: &Path,
    ) -> Result<rc_vfs::Result<rc_vfs::Entry>, Stop> {
        let mut retries = 0;
        loop {
            let src = Arc::clone(&self.src);
            let looked = self.job.control.or_cancel(src.stat(path)).await?;
            let Err(error) = &looked else {
                return Ok(looked);
            };
            if !self.again(link, &mut retries, error).await? {
                return Ok(looked);
            }
        }
    }

    /// Lists the folder `path`, again after a break.
    pub(super) async fn list_at(
        &mut self,
        link: &mut Link,
        path: &Path,
    ) -> Result<rc_vfs::Result<rc_vfs::Listed>, Stop> {
        let mut retries = 0;
        loop {
            let src = Arc::clone(&self.src);
            let listed = self.job.control.or_cancel(src.list_counted(path)).await?;
            let Err(error) = &listed else {
                return Ok(listed);
            };
            if !self.again(link, &mut retries, error).await? {
                return Ok(listed);
            }
        }
    }
}
