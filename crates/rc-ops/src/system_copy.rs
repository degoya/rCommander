//! A copy from disk to disk through the operating system's own call (RC-110-65,
//! `rc_vfs::Vfs::copy_file`): `CopyFileExW` on Windows - a copy within one SMB share stays on the
//! server -, `copy_file_range` on Linux - a reflink where the file system has one. A file of
//! [`SYSTEM_COPY_MIN`] bytes or more takes it between two places on this machine's disks, unless
//! the job verifies (the stream computes the source's checksum on its way) or the file's part is
//! continued; everything else is streamed (`stream_pair.rs`).
//!
//! Between two places of one SSH connection the server copies in the same way (RC-130-87,
//! `copy-data`): no contents cross the line. The job has to stay on one connection - two to the
//! same server are two servers here -, the setting has to be on, and a server that says it does
//! not copy is not asked again by this job. Files as root are streamed: a new one gets its owner,
//! rights and time through its open handle.
//!
//! It keeps what the stream keeps: the progress counts the bytes the system copied, a pause
//! holds the copy at its next piece and a cancel stops it; the file is written under a hidden
//! temporary name ([`system_copy_path`]) and takes its target's name as a part does
//! ([`Runner::settle`], the overwrite rules with it), then gets its zone ([`Runner::keep_zone`],
//! RC-110-56) and its time and attributes ([`Runner::preserve`]). A cancel, a failure or a name
//! refused leaves nothing.
//!
//! A system copy that fails - a file system without the call, a file another program holds open
//! for writing, a share that stopped answering - is not the file's failure: the file is streamed
//! instead, from its start, and the stream's outcome counts, its retries after a lost connection
//! included. Only a lost connection to a server is met here: a stream would need it too. It is
//! waited for and opened again as for a stream ([`Runner::recover`]), and the file starts over -
//! unless its copy was whole and only its name was missing. A server that did not even copy the
//! start of a file in time is not asked again by this job: the file is streamed.

use std::{io, path::Path, sync::Arc, time::Duration};

use rc_vfs::{BackendId, CopyWatch, EntryKind, VfsError};
use tokio::time::MissedTickBehavior;

use crate::{
    Failure, OpsError,
    copy::Moved,
    resume::{Placement, is_connection_lost},
    runner::{Runner, Step},
    staging::remove_leftover,
    temp_name::{part_path, system_copy_path},
    walk::Item,
};

/// The smallest file copied through the system: below it a file is a few of the stream's
/// buffers, and the call's own work - on Windows the file's streams and attributes looked at -
/// costs more than it saves. On a server too: opening both files, asking for their lengths, the
/// piece itself, the rights and closing them are some seven round trips more than the few
/// buffers a small file is.
pub(crate) const SYSTEM_COPY_MIN: u64 = 1 << 20;

/// How often a running system copy's bytes are counted and the job's pause and cancel looked at.
const LOOK: Duration = Duration::from_millis(50);

/// Whether a server did not answer in time.
fn is_timeout(error: &OpsError) -> bool {
    matches!(error, OpsError::Vfs(VfsError::Io { source, .. })
        if source.kind() == io::ErrorKind::TimedOut)
}

/// How far the copy of a file has come, across the tries a lost connection takes.
#[derive(Default)]
struct Stage {
    /// The length of the whole copy under the temporary name, which lacks its target's name; set
    /// too while it is not known whether it got it.
    whole: Option<u64>,
    checked: bool,
    /// The old target is gone, and the copy is the only one there: it stays.
    only_copy: bool,
}

impl Runner {
    /// Whether `item` is copied through the system: disk to disk or within one server's
    /// connection, large enough, a fresh copy (not a part continued) of a job that does not verify.
    fn by_system(&self, item: &Item, placement: &Placement) -> bool {
        let here = self.src_id == BackendId::Local && self.dst_id == Some(BackendId::Local);
        (here || self.by_server())
            && !self.options.verify
            && !placement.resume
            && item.entry.size >= SYSTEM_COPY_MIN
    }

    /// Whether the job stays on one SSH connection that may copy by itself.
    fn by_server(&self) -> bool {
        self.copy_on_server
            && matches!(self.src_id, BackendId::Sftp { .. })
            && self.dst_id.as_ref() == Some(&self.src_id)
            && !self.dst.settles_new_files()
    }

    /// Copies `item` to `placement.dest` through the system's own copy. `None` where the file
    /// goes the stream's way: it does not qualify, or the system's copy failed - nothing of it is
    /// left then, and the progress stands where it stood.
    pub(crate) async fn copy_by_system(
        &mut self,
        item: &Item,
        placement: &Placement,
    ) -> Result<Option<Moved>, Step> {
        if !self.by_system(item, placement) {
            return Ok(None);
        }
        let temp = system_copy_path(&placement.dest, self.job.id);
        let start = self.progress.bytes_done;
        let on_server = self.src_id != BackendId::Local;
        let mut stage = Stage::default();
        let mut retries = 0_u32;
        loop {
            self.failed_on = None;
            let step = match self
                .try_system_copy(item, placement, &temp, &mut stage)
                .await
            {
                Ok(true) => {
                    self.has_arrived(&placement.dest);
                    self.keep_zone(item, &placement.dest).await;
                    self.preserve(item, &placement.dest).await;
                    return Ok(Some(Moved::Copied));
                }
                Ok(false) => {
                    self.progress.restart_file(start);
                    return Ok(None);
                }
                Err(step) => step,
            };
            let stopped = match step {
                Step::Fail(error) if on_server && is_connection_lost(&error) => {
                    let hung = self.progress.bytes_done == start && is_timeout(&error);
                    let mut why = Failure::new(&self.src_path(&item.path), &error);
                    why.target = self.failed_on.take().map(Box::new);
                    match self.recover(&mut retries, why).await {
                        Ok(()) => {
                            if stage.whole.is_none() {
                                self.progress.restart_file(start);
                                if hung {
                                    self.copy_on_server = false;
                                    remove_leftover(self.dst.as_ref(), &temp).await;
                                    return Ok(None);
                                }
                            }
                            continue;
                        }
                        Err(stop) => stop,
                    }
                }
                step => step,
            };
            if !stage.only_copy {
                remove_leftover(self.dst.as_ref(), &temp).await;
            }
            return Err(stopped);
        }
    }

    /// One try to copy `item` to `temp` and to give it its target's name, going on from `stage`.
    /// `false` where the system's copy failed and the file is to be streamed; nothing of it is left.
    /// On an error the caller removes `temp`.
    async fn try_system_copy(
        &mut self,
        item: &Item,
        placement: &Placement,
        temp: &Path,
        stage: &mut Stage,
    ) -> Result<bool, Step> {
        if let Some(length) = stage.whole {
            if self.took_its_name(temp, &placement.dest, length).await {
                return Ok(true);
            }
            if !self.still_whole(temp, length).await? {
                *stage = Stage::default();
            }
        }
        let copied = match stage.whole {
            Some(length) => length,
            None => {
                // What a run killed in the middle left there, and a part an earlier copy left that
                // is not continued: the stream would write over it.
                remove_leftover(self.dst.as_ref(), temp).await;
                remove_leftover(self.dst.as_ref(), &part_path(&placement.dest)).await;
                match self.run_system_copy(item, temp).await {
                    Ok(copied) => copied,
                    Err(Step::Fail(error)) if !(self.by_server() && is_connection_lost(&error)) => {
                        tracing::debug!(
                            code = error.code(),
                            "the system's copy failed, the file is streamed: {error}"
                        );
                        if matches!(error, OpsError::Vfs(VfsError::Unsupported { .. })) {
                            self.copy_on_server = false;
                        }
                        remove_leftover(self.dst.as_ref(), temp).await;
                        return Ok(false);
                    }
                    Err(step) => return Err(step),
                }
            }
        };
        stage.whole = Some(copied);
        if !stage.checked {
            // Never compared: a job that verifies streams its files.
            let not_verified = blake3::Hasher::new().finalize();
            self.check_copy(item, temp, &not_verified, copied).await?;
            stage.checked = true;
        }
        match self.settle(temp, &placement.dest, placement.mode).await {
            Ok(()) => Ok(true),
            Err(unsettled) => {
                stage.only_copy |= unsettled.keep_part;
                Err(unsettled.step)
            }
        }
    }

    /// Whether the whole copy of `length` bytes is still at `temp` after the connection was lost.
    async fn still_whole(&self, temp: &Path, length: u64) -> Result<bool, Step> {
        match self.dst.stat(temp).await {
            Ok(there) => Ok(there.kind == EntryKind::File && there.size == length),
            Err(VfsError::NotFound { .. }) => Ok(false),
            Err(error) => Err(error.into()),
        }
    }

    /// Runs the system's copy of `item` to `temp` to its end, counting its bytes as progress; a
    /// pause holds it, a cancel stops it - and waits until its thread removed what it wrote. A
    /// failure is the system copy's own: the stream tries the file then.
    async fn run_system_copy(&mut self, item: &Item, temp: &Path) -> Result<u64, Step> {
        let watch = Arc::new(CopyWatch::made_with(self.settled_mode(item)));
        let dst = Arc::clone(&self.dst);
        let copy = dst.copy_file(&item.path, temp, Arc::clone(&watch));
        tokio::pin!(copy);
        let mut look = tokio::time::interval(LOOK);
        look.set_missed_tick_behavior(MissedTickBehavior::Delay);
        let mut counted = 0_u64;
        loop {
            tokio::select! {
                biased;
                done = &mut copy => {
                    let copied = done?;
                    self.count_copied(&mut counted, copied);
                    return Ok(copied);
                }
                _ = look.tick() => {
                    self.count_copied(&mut counted, watch.copied());
                    let control = &self.job.control;
                    if control.is_paused() || control.is_cancelled() {
                        watch.set_paused(true);
                        let held = self.checkpoint().await;
                        watch.set_paused(false);
                        if let Err(stop) = held {
                            watch.cancel();
                            // Its answer is the cancel; what counts is that it ended.
                            let _ = (&mut copy).await;
                            return Err(stop.into());
                        }
                    }
                }
            }
        }
    }

    /// Counts the bytes of `copied` not yet `counted` as progress.
    fn count_copied(&mut self, counted: &mut u64, copied: u64) {
        if copied > *counted {
            self.progress.count(copied - *counted);
            *counted = copied;
            self.tick(false);
        }
    }
}
