//! A file onto a plugin's drive that goes there whole or not at all, such as object storage, after a
//! lost connection (RC-130-72): tried again like every other transfer - as often, after the same
//! waits, then the job pauses as resumable (`resume.rs`) -, but from its start, as there is no part
//! to continue. Only there: a tree that shows a file as it grows is left with a half one, which
//! nobody can tell from another's, and one that takes parts without continuing them fails as before.
//!
//! What was under the name stays until a try succeeds. What is there before the next one is one of:
//!
//! - **nothing, or the file agreed to be replaced**: the file is written again;
//! - **the file itself**, where the connection broke once every byte was handed over and only the
//!   answer was lost: it counts as copied, and is neither sent again nor asked about. No answer
//!   says which version a write made, and a file of the same size may be anybody's, so the
//!   contents decide: the source and the target are read and compared, the target as one version;
//! - **another file**: it is not replaced. The person is asked, as about any target that was taken
//!   since the question (`versions.rs`). So it is where the two cannot be compared.
//!
//! A try that broke off before its last byte left nothing, so a file under a free name is another's
//! then and is not even compared. A file that comes out of an archive waits only for its target: an
//! archive that ends early is damaged, and no connection brings the rest.

use std::path::Path;

use rc_vfs::{BackendId, EntryKind, VfsError, WriteMode};

use crate::{
    Failure, OpsError,
    copy::Moved,
    resume::{Placement, is_connection_lost},
    runner::{Runner, Step},
    versions::{Ending, SourceVersions},
    walk::Item,
};

/// What the tries before this one leave open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Before {
    /// There was none.
    First,
    /// None of them handed the whole file over.
    Nothing,
    /// One did, and nobody knows whether it arrived.
    PerhapsWritten,
}

impl Runner {
    /// Whether the target is a tree whose files start over after a lost connection.
    pub(crate) fn starts_over(&self) -> bool {
        let tree = self.dst.tree_features();
        tree.is_some_and(|tree| tree.whole_writes)
    }

    /// [`Runner::copy_one`], again from the start after a lost connection. A rename within the tree
    /// is not repeated.
    pub(crate) async fn copy_starting_over(
        &mut self,
        item: &Item,
        placement: &Placement,
    ) -> Result<Moved, Step> {
        let start = self.progress.bytes_done;
        let mut retries = 0_u32;
        let mut before = Before::First;
        loop {
            self.progress.restart_file(start);
            self.failed_on = None;
            self.target_answered = false;
            self.ending = Ending::default();
            let error = match self.try_whole(item, placement, before).await {
                Err(Step::Fail(error)) if !self.rename_ok && self.waits_after(&error) => error,
                ended => return ended,
            };
            if matches!(self.ending, Ending::Whole) {
                before = Before::PerhapsWritten;
            } else if before == Before::First {
                before = Before::Nothing;
            }
            let mut why = Failure::new(&self.src_path(&item.path), &error);
            why.target = self.failed_on.take().map(Box::new);
            // Cancelled while it waited: there is nothing to remove.
            self.recover(&mut retries, why).await?;
        }
    }

    /// One try, after a look at what the ones before left.
    async fn try_whole(
        &mut self,
        item: &Item,
        placement: &Placement,
        before: Before,
    ) -> Result<Moved, Step> {
        let taken = before != Before::First && self.met_another(placement).await?;
        if !taken {
            let moved = self.copy_one(item, &placement.dest, placement.mode).await?;
            if moved != Moved::Taken {
                return Ok(moved);
            }
        }
        // Also when the file of an earlier try shows up only now.
        if before == Before::PerhapsWritten && self.has_landed(item, &placement.dest).await? {
            self.has_arrived(&placement.dest);
            self.keep_zone(item, &placement.dest).await;
            self.preserve(item, &placement.dest).await;
            return Ok(Moved::Copied);
        }
        Ok(Moved::Taken)
    }

    /// Whether `error` is a lost connection that may come back.
    fn waits_after(&self, error: &OpsError) -> bool {
        let of_target = self.target_answered || matches!(self.ending, Ending::Whole);
        is_connection_lost(error)
            && (of_target || !matches!(self.src_id, BackendId::Archive { .. }))
    }

    /// Whether the target is neither free nor the file agreed to be replaced: told by its version,
    /// by its size and time where the tree knows none.
    async fn met_another(&self, placement: &Placement) -> Result<bool, Step> {
        let dest = &placement.dest;
        let agreed = match placement.mode {
            WriteMode::CreateNew => None,
            WriteMode::Truncate | WriteMode::Append => match self.agreed(dest) {
                Some(agreed) => Some(agreed),
                None => return Ok(false),
            },
        };
        if let Some(version) = agreed.and_then(|agreed| agreed.version.as_ref())
            && let Some(versions) = self.dst.versions()
        {
            return match versions.version(dest).await {
                Ok(now) => Ok(now.as_ref() != Some(version)),
                Err(VfsError::NotFound { .. }) => Ok(false),
                Err(error) => Err(error.into()),
            };
        }
        match self.dst.stat(dest).await {
            Ok(now) => Ok(agreed.is_none_or(|agreed| !agreed.looks_like(&now))),
            Err(VfsError::NotFound { .. }) => Ok(false),
            Err(error) => Err(error.into()),
        }
    }

    /// Whether the file at `dest` holds what the source `item` holds now. `false` also where one of
    /// them cannot be read; a lost connection is an error.
    async fn has_landed(&mut self, item: &Item, dest: &Path) -> Result<bool, Step> {
        match self.same_contents(item, dest).await {
            Err(Step::Fail(error)) if !is_connection_lost(&error) => {
                tracing::warn!(
                    path = %dest.display(),
                    code = error.code(),
                    "a file whose copy may have arrived could not be compared"
                );
                Ok(false)
            }
            compared => compared,
        }
    }

    async fn same_contents(&mut self, item: &Item, dest: &Path) -> Result<bool, Step> {
        let there = self.dst.stat(dest).await?;
        if there.is_dir_like() {
            return Ok(false);
        }
        let now = self.src.stat(&item.path).await?;
        // A link may state its own size, and a tree that knows no size states none.
        let sized = matches!(now.kind, EntryKind::File) && there.size > 0;
        if sized && now.size != there.size {
            return Ok(false);
        }
        let mut ours = blake3::Hasher::new();
        self.hash_prefix(&item.path, u64::MAX, &mut ours).await?;
        // Asked for its version anew: what is compared is one file from its start to its end.
        let reader = SourceVersions::default()
            .open(self.dst.as_ref(), dest, 0)
            .await?;
        let mut theirs = blake3::Hasher::new();
        let mut buffer = vec![0_u8; self.buffer_size];
        self.read_all(reader, dest, &mut buffer, |_, chunk| {
            theirs.update(chunk);
        })
        .await?;
        Ok(ours.finalize() == theirs.finalize())
    }
}
