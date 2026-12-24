//! Delete and mkdir.
//!
//! Into the recycle bin, each source goes in one call - the bin takes a folder whole, and it
//! can be restored whole. Permanently, the plan is walked backwards: files first, each
//! directory once it is empty; a directory still holding a skipped entry is left standing
//! without a further question. Links are removed, never followed. On an SFTP server the files
//! between two directories of the plan go [`REMOVALS_AT_ONCE`] at a time (RC-120-27), each
//! removal a round trip of its own; their outcomes are taken in the plan's order, so the
//! failures and the counts are what one at a time gives. FTP and the disks go one at a time.
//!
//! A synchronization's delete looks at each source before it goes, and leaves one that is not what
//! was compared (`seen.rs`, RC-130-26).

use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use futures_util::future;
use rc_vfs::{BackendId, EntryKind, Vfs, VfsError, VfsPath};

use crate::{
    DeleteMode, Failure, JobState, OpsError,
    runner::{Runner, Step, Stop, attempt},
    walk::{Item, Subtrees, tally},
};

/// How many files of a server's folder a permanent delete has on their way at once.
const REMOVALS_AT_ONCE: usize = 16;

/// Creates the directory `path`, refusing one that exists.
async fn make_dir(vfs: &dyn Vfs, path: &Path) -> Result<(), Step> {
    match vfs.stat(path).await {
        Ok(_) => Err(VfsError::AlreadyExists {
            path: path.to_path_buf(),
        }
        .into()),
        Err(VfsError::NotFound { .. }) => Ok(vfs.mkdir(path, true).await?),
        Err(error) => Err(error.into()),
    }
}

impl Runner {
    pub(crate) async fn delete(
        &mut self,
        sources: &[VfsPath],
        mode: DeleteMode,
    ) -> Result<(), Stop> {
        let mut items = self.plan(sources).await?;
        match (mode, self.trash.clone()) {
            (DeleteMode::Trash, Some(trash)) => {
                let mut subtrees = Subtrees::new(&items);
                let tops = items
                    .iter()
                    .enumerate()
                    .filter(|(_, item)| item.rel.components().count() == 1);
                for (at, item) in tops {
                    self.checkpoint().await?;
                    let path = self.src_path(&item.path);
                    self.progress.current = Some(path.clone());
                    // The bin takes the folder with all that is in it by now.
                    if self.may_delete(&path).await? {
                        let _trashed = attempt!(
                            self,
                            &path,
                            trash.trash(&item.path).await.map_err(Step::from)
                        );
                    }
                    let (files, bytes) = subtrees.tally(at);
                    self.count_done(files, bytes);
                }
            }
            (DeleteMode::Trash, None) => {
                // Refused at submit; kept for a backend registered again without a bin.
                if let Some(source) = sources.first() {
                    let error = OpsError::TrashUnavailable {
                        path: source.path.clone(),
                    };
                    return Err(Stop::Failed(Box::new(Failure::new(source, &error))));
                }
            }
            (DeleteMode::Permanent, _) => {
                let tops: Vec<VfsPath> = items
                    .iter()
                    .filter(|item| item.rel.components().count() == 1)
                    .map(|item| self.src_path(&item.path))
                    .collect();
                let staying = self.staying(&tops).await?;
                if !staying.is_empty() {
                    let (gone, stay): (Vec<Item>, Vec<Item>) = items
                        .into_iter()
                        .partition(|item| !item.path.ancestors().any(|at| staying.contains(at)));
                    let (count, bytes) = tally(stay.iter());
                    self.count_done(count, bytes);
                    items = gone;
                }
                self.delete_permanently(&items).await?;
            }
        }
        Ok(())
    }

    /// The plan backwards: files first, each directory once it is empty.
    async fn delete_permanently(&mut self, items: &[Item]) -> Result<(), Stop> {
        let src = Arc::clone(&self.src);
        let at_once = match self.src_id {
            BackendId::Sftp { .. } => REMOVALS_AT_ONCE,
            _ => 1,
        };
        // Entries (and their ancestors) that stay because something was skipped.
        let mut kept: Vec<PathBuf> = Vec::new();
        let backwards: Vec<&Item> = items.iter().rev().collect();
        let mut next = 0;
        while let Some(&item) = backwards.get(next) {
            self.checkpoint().await?;
            if item.entry.kind == EntryKind::Dir {
                next += 1;
                if kept.iter().any(|rel| rel.starts_with(&item.rel)) {
                    continue;
                }
                let at = self.src_path(&item.path);
                let removed = attempt!(
                    self,
                    &at,
                    src.remove_dir(&item.path, false).await.map_err(Step::from)
                );
                if removed.is_none() {
                    kept.push(item.rel.clone());
                }
                continue;
            }
            let files: Vec<&Item> = backwards[next..]
                .iter()
                .take(at_once)
                .take_while(|item| item.entry.kind != EntryKind::Dir)
                .copied()
                .collect();
            next += files.len();
            // At most `at_once` files, so all of them go at once; `join_all` keeps their order.
            // (A stream's `map` closure here makes the job's future not `Send` for every
            // lifetime, which `tokio::spawn` needs.)
            let removals: Vec<_> = files
                .iter()
                .map(|file| src.remove_file(&file.path))
                .collect();
            let outcomes: Vec<rc_vfs::Result<()>> = future::join_all(removals).await;
            // Once a file of the batch was tried again, the batch's earlier answers are stale: what
            // made them fail may be gone, so each later file is removed again rather than
            // reported with the old error (as one at a time would).
            let mut stale = false;
            for (file, outcome) in files.into_iter().zip(outcomes) {
                let at = self.src_path(&file.path);
                self.progress.current = Some(at.clone());
                // The removal done above, then - on a retry - once more.
                let mut done = Some(outcome);
                let removed = attempt!(
                    self,
                    &at,
                    match done.take() {
                        Some(outcome) if !stale || outcome.is_ok() => outcome,
                        _ => {
                            stale = true;
                            src.remove_file(&file.path).await
                        }
                    }
                    .map_err(Step::from)
                );
                if removed.is_none() {
                    kept.push(file.rel.clone());
                }
                self.count_done(1, file.entry.size);
            }
        }
        Ok(())
    }

    pub(crate) async fn mkdir(&mut self, path: &VfsPath) -> Result<(), Stop> {
        self.job
            .update(|snapshot| snapshot.state = JobState::Running);
        self.progress.files_total = 1;
        self.progress.current = Some(path.clone());
        let vfs = Arc::clone(&self.dst);
        let _made = attempt!(self, path, make_dir(vfs.as_ref(), &path.path).await);
        self.count_done(1, 0);
        Ok(())
    }
}
