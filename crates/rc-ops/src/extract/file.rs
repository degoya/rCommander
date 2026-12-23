//! One file out of an archive: the conflict at its target, the copy, and the password it may need.

use std::{path::Path, sync::Arc};

use rc_vfs::{Entry, Vfs, VfsError, VfsPath, WriteMode};

use super::{Plan, needs_password, target_path};
use crate::{
    ErrorChoice, Failure, OpsError,
    copy::Moved,
    runner::{Runner, Step, Stop, attempt},
    staging::Resolved,
    walk::Item,
};

impl Runner {
    /// The conflict and the copy of one file, `seen` what the look for a link found at its target. A
    /// target that is another file by the time the new one takes the name, or gone, is asked about
    /// again, once, as a copy's is (`copy.rs`).
    pub(super) async fn unpack_file(
        &mut self,
        plan: &mut Plan,
        item: &Item,
        at: &VfsPath,
        seen: rc_vfs::Result<Entry>,
    ) -> Result<(), Stop> {
        let source = self.src_path(&item.path);
        let mut seen = Some(seen);
        let mut asked_again = false;
        loop {
            let resolved = attempt!(
                self,
                at,
                self.resolve_seen(item, &source, at, seen.take()).await
            );
            let (dest, mode) = match resolved {
                Some(Resolved::Write(placement)) => (placement.dest, placement.mode),
                // Only a restored job finds a file complete; an unpacking is never restored.
                Some(Resolved::Skip | Resolved::Complete) => {
                    // A conflict answer skipped it.
                    self.job.update(|snapshot| snapshot.skipped += 1);
                    return Ok(());
                }
                None => return Ok(()),
            };
            if !self.unpack_to(plan, item, &dest, mode).await? {
                return Ok(());
            }
            if asked_again {
                let taken = OpsError::Vfs(VfsError::AlreadyExists { path: dest });
                let failure = Failure::new(&source, &taken);
                self.job.update(|snapshot| snapshot.failures.push(failure));
                return Ok(());
            }
            asked_again = true;
            // What took the name may be a link.
            let dst = Arc::clone(&self.dst);
            seen = attempt!(
                self,
                at,
                target_path::not_a_link(dst.as_ref(), &at.path).await
            );
            if seen.is_none() {
                return Ok(());
            }
        }
    }

    /// Copies one file out to `dest`, a password asked for where it needs one; whether another file
    /// took the name, or the place of the one to replace. Any other failure is listed.
    async fn unpack_to(
        &mut self,
        plan: &mut Plan,
        item: &Item,
        dest: &Path,
        mode: WriteMode,
    ) -> Result<bool, Stop> {
        let source = self.src_path(&item.path);
        self.progress.begin_file(source.clone(), item.entry.size);
        let start = self.progress.bytes_done;
        let mut taken = false;
        loop {
            self.progress.restart_file(start);
            let error = match self.copy_one(item, dest, mode).await {
                Ok(moved) => {
                    taken = moved == Moved::Taken;
                    break;
                }
                Err(Step::Stop(stop)) => return Err(stop),
                Err(Step::Fail(error)) => error,
            };
            if needs_password(&error) && !plan.declined {
                if let Some(typed) = self
                    .ask_password(&plan.archive, plan.password.is_some())
                    .await?
                {
                    plan.fs =
                        self.archive_fs(&plan.outer, &plan.archive, plan.format, Some(&typed));
                    plan.fs.expect_reads(plan.walk.clone());
                    plan.password = Some(typed);
                    self.src = Arc::clone(&plan.fs) as Arc<dyn Vfs>;
                    continue;
                }
                plan.declined = true;
            }
            if needs_password(&error) {
                let failure = Failure::new(&source, &error);
                self.job.update(|snapshot| snapshot.failures.push(failure));
                break;
            }
            if self.failed(&source, error).await? == ErrorChoice::Skip {
                break;
            }
        }
        self.progress.bytes_done = start;
        Ok(taken)
    }
}
