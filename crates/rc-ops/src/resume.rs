//! Resuming a transfer (RC-060-07): a copy to or from a server - or from disk to disk, RC-080-04 -
//! writes `<name>.rcpart` and keeps it when the connection goes, waits, reconnects and continues
//! from what the part holds.
//!
//! A file continues only when that is safe; otherwise it starts over, and a spliced file never
//! comes about:
//!
//! - the source still has the size and modification time the job saw (a [`FileMark`] across a
//!   restart, the plan within one run);
//! - the part is no longer than the source, and its last [`TAIL_CHECK`] bytes are the source's
//!   bytes at the same place - of a move, whose source goes afterwards, all of a part this run
//!   did not begin (`part_origin.rs`, RC-130-25);
//! - this run began the part, or the job was told to continue the one it found;
//! - of a source with versions, the one this run began with (`versions.rs`, RC-130-13), and a part
//!   goes as soon as the source is seen to be another one. A copy that continues a part an earlier
//!   job left goes by its length and tail alone: a source changed since in its first part only is
//!   not told apart;
//! - the source reads from the offset (`open_read_at`: a seek, SFTP's offset reads, FTP's `REST`)
//!   and the part takes more at its end (`WriteMode::Append`: SFTP's append, FTP's `APPE`) - a
//!   server that refuses either starts the file over.
//!
//! A lost connection (an I/O error of the kinds a broken link has, [`is_connection_lost`]) is
//! retried [`RetryPolicy::attempts`] times with a growing wait, each time on a backend the
//! [`Reconnect`] hook opened again; then the job pauses as resumable, the lost connection in
//! its failures while it waits, and `ops.resume` tries again. A cancel, or any other failure,
//! removes the part, as a cancelled copy always did; a part that cannot be removed is logged.
//! A complete part whose old target is gone already stays (`staging.rs`, RC-110-25). Onto a plugin's
//! drive that takes a file whole the same retries start it over (`start_over.rs`).

use std::{io, path::Path, sync::Arc, time::Duration};

use async_trait::async_trait;
use rc_vfs::{BackendId, Settled, Vfs, VfsError, WriteMode};
use tokio::io::AsyncReadExt;

use crate::{
    Failure, JobChange, OpsError,
    copy::Moved,
    part_origin::PartOrigin,
    persist::{FileMark, MARK_MIN_BYTES},
    runner::{Runner, Step, Stop},
    servers::reopened,
    staging::{is_remote, open_part, remove_leftover},
    stream_pair::Streams,
    temp_name::part_path,
    walk::Item,
    write_guard::Written,
};

/// The bytes before the offset compared between source and part before a file continues.
pub const TAIL_CHECK: u64 = 64 * 1024;
/// Retries of a lost connection before a job pauses, unless configured.
pub const DEFAULT_RETRY_ATTEMPTS: u32 = 3;
/// The first wait before a retry, unless configured; each further one doubles it.
pub const DEFAULT_RETRY_DELAY: Duration = Duration::from_secs(5);

/// How a transfer meets a lost connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RetryPolicy {
    /// Retries before the job pauses; 0 pauses at once.
    pub attempts: u32,
    /// The wait before the first retry; it doubles with each one.
    pub delay: Duration,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        Self {
            attempts: DEFAULT_RETRY_ATTEMPTS,
            delay: DEFAULT_RETRY_DELAY,
        }
    }
}

impl RetryPolicy {
    /// The wait before retry `done + 1`: the delay, doubled for each retry before it.
    #[must_use]
    pub fn wait(&self, done: u32) -> Duration {
        self.delay.saturating_mul(1_u32 << done.min(16))
    }
}

/// Opens a server's backend again after its connection was lost: the engine's opens a new
/// session where the old one is gone, and registers the backend with the queue. It also names
/// the server a file came from, for its Mark-of-the-Web (RC-110-56).
#[async_trait]
pub trait Reconnect: Send + Sync {
    /// The backend of `backend` as it works now.
    ///
    /// # Errors
    ///
    /// Why it cannot be had; the retry counts as failed.
    async fn reconnect(&self, backend: &BackendId) -> Result<Arc<dyn Vfs>, OpsError>;

    /// The name of the server the backend last opened for `backend` reaches
    /// ([`crate::Backend::on_server`]); `None` when none is open.
    fn server(&self, _backend: &BackendId) -> Option<String> {
        None
    }

    /// The server `backend` reaches as a URL without credentials (`sftp://host:22/`), the
    /// `HostUrl` of a file copied from it; `None` when it is not known.
    async fn host_url(&self, _backend: &BackendId) -> Option<String> {
        None
    }
}

/// Whether `error` is a connection that broke - worth a retry, never a reason to remove a part.
/// A share that stopped answering is one too (`drive_timed_out`, RC-080-04).
#[must_use]
pub fn is_connection_lost(error: &OpsError) -> bool {
    matches!(error, OpsError::Vfs(error) if is_backend_lost(error))
}

/// [`is_connection_lost`] for a backend's own error.
#[must_use]
pub fn is_backend_lost(error: &VfsError) -> bool {
    if matches!(error, VfsError::TimedOut { .. }) {
        return true;
    }
    let VfsError::Io { source, .. } = error else {
        return false;
    };
    matches!(
        source.kind(),
        io::ErrorKind::ConnectionAborted
            | io::ErrorKind::ConnectionReset
            | io::ErrorKind::ConnectionRefused
            | io::ErrorKind::NotConnected
            | io::ErrorKind::BrokenPipe
            | io::ErrorKind::TimedOut
            | io::ErrorKind::UnexpectedEof
            | io::ErrorKind::NetworkDown
            | io::ErrorKind::NetworkUnreachable
            | io::ErrorKind::HostUnreachable
    )
}

/// Where a file goes and how: its target, how an existing target is met when the part is
/// renamed (`CreateNew` or `Truncate`), and whether its part file is continued.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Placement {
    pub(crate) dest: std::path::PathBuf,
    pub(crate) mode: WriteMode,
    pub(crate) resume: bool,
}

impl Placement {
    pub(crate) fn new(dest: std::path::PathBuf, mode: WriteMode) -> Self {
        Self {
            dest,
            mode,
            resume: false,
        }
    }
}

impl Runner {
    /// A staged file through its part file, retried and continued after a lost connection;
    /// renamed instead where a move stays on one backend.
    pub(crate) async fn copy_resuming(
        &mut self,
        item: &Item,
        placement: &Placement,
    ) -> Result<Moved, Step> {
        if self.rename_ok {
            return self.copy_one(item, &placement.dest, placement.mode).await;
        }
        // An MCP job writes no file where MCP never writes (`write_guard.rs`).
        self.admit_write(&placement.dest, Written::File).await?;
        let part = part_path(&placement.dest);
        // Disk to disk, the system's own copy where it can (`system_copy.rs`, RC-110-65).
        if let Some(moved) = self.copy_by_system(item, placement).await? {
            return Ok(moved);
        }
        let start = self.progress.bytes_done;
        let mut origin = PartOrigin::of(placement);
        let mut retries = 0_u32;
        // The old target is gone and the part is the only copy on the server: it stays.
        let mut keep_part = false;
        // The complete part's length while its rename is not known to have happened.
        let mut renaming = None;
        loop {
            if let Some(length) = renaming.take()
                && self.took_its_name(&part, &placement.dest, length).await
            {
                self.has_arrived(&placement.dest);
                self.keep_zone(item, &placement.dest).await;
                self.preserve(item, &placement.dest).await;
                return Ok(Moved::Copied);
            }
            self.progress.restart_file(start);
            let attempt = match self.write_part(item, placement, &part, &mut origin).await {
                Ok(()) => match self.settle(&part, &placement.dest, placement.mode).await {
                    Ok(()) => Ok(()),
                    Err(unsettled) if unsettled.taken => {
                        self.failed_on = None;
                        return Ok(Moved::Taken);
                    }
                    Err(unsettled) => {
                        keep_part |= unsettled.keep_part;
                        renaming = Some(self.progress.bytes_done.saturating_sub(start));
                        Err(unsettled.step)
                    }
                },
                Err(step) => Err(step),
            };
            match attempt {
                Ok(()) => {
                    self.has_arrived(&placement.dest);
                    self.keep_zone(item, &placement.dest).await;
                    self.preserve(item, &placement.dest).await;
                    return Ok(Moved::Copied);
                }
                Err(Step::Fail(error)) if is_connection_lost(&error) => {
                    let mut why = Failure::new(&self.src_path(&item.path), &error);
                    why.target = self.failed_on.take().map(Box::new);
                    if let Err(stop) = self.recover(&mut retries, why).await {
                        // Cancelled while it waited: the part goes, as with any cancel.
                        if !keep_part && !self.part_stays(&stop) {
                            remove_leftover(self.dst.as_ref(), &part).await;
                        }
                        return Err(stop);
                    }
                }
                Err(step) => {
                    // A complete part whose rename was refused is no start of anything.
                    let stays = renaming.is_none() && self.part_stays(&step);
                    if !keep_part && !stays {
                        remove_leftover(self.dst.as_ref(), &part).await;
                    }
                    return Err(step);
                }
            }
        }
    }

    /// Whether the rename whose answer a lost connection took had happened (RC-120-95): the part
    /// is gone and a file of its `length` has the target's name. The file is then not sent again,
    /// only to find itself in the way.
    async fn took_its_name(&self, part: &Path, dest: &Path, length: u64) -> bool {
        matches!(self.dst.stat(part).await, Err(VfsError::NotFound { .. }))
            && matches!(self.dst.stat(dest).await, Ok(there) if !there.is_dir_like() && there.size == length)
    }

    /// Writes the part file whole: from the start, or from where it ends when that is safe.
    async fn write_part(
        &mut self,
        item: &Item,
        placement: &Placement,
        part: &Path,
        origin: &mut PartOrigin,
    ) -> Result<(), Step> {
        self.failed_on = None;
        // Where the source has versions, a part of this run is of the one read then (RC-130-13).
        let same = self.same_source(item).await?;
        if !same {
            // What it holds is of another version, whatever ends this try.
            *origin = PartOrigin::Unknown;
            remove_leftover(self.dst.as_ref(), part).await;
        }
        let mut offset = if *origin == PartOrigin::Unknown {
            0
        } else {
            self.resume_offset(item, part).await?
        };
        if offset > 0 && !self.trusted(item, part, offset, origin).await? {
            offset = 0;
        }
        let mut hasher = blake3::Hasher::new();
        if offset > 0 && self.options.verify {
            // The check after the copy covers the whole file: the part's bytes too.
            self.hash_prefix(&item.path, offset, &mut hasher).await?;
        }
        let pair = self.one_ftp_pair().await?;
        let mut streams = None;
        if offset > 0 {
            streams = self.open_at(item, part, offset).await?;
            if streams.is_none() {
                offset = 0;
                hasher = blake3::Hasher::new();
            }
        }
        let streams = match streams {
            Some(streams) => streams,
            None => {
                // Until it is made anew, what has the part's name is not of this try.
                *origin = PartOrigin::Unknown;
                let reader = self.open_source(&item.path, 0).await?;
                let settled = Settled {
                    mode: self.settled_mode(item),
                    size: self.size_first(item).await,
                    ..Settled::default()
                };
                let writer = open_part(self.dst.as_ref(), part, settled)
                    .await
                    .map_err(|error| self.target_refused(error, part))?;
                *origin = PartOrigin::ThisRun;
                Streams {
                    reader,
                    writer,
                    kept_first: self.kept_first(settled.size),
                }
            }
        };
        // Only now: the mark lets a restart continue the part without asking (RC-130-25).
        self.keep_mark(item, placement).await;
        self.progress.count(offset);
        self.tick(false);
        self.land(item, streams, pair, part, hasher, offset).await
    }

    /// The source from `offset` and the part opened to append; `None` when either side refuses
    /// (a server without `REST` or `APPE`): the file starts over. A lost connection is an error.
    async fn open_at(
        &self,
        item: &Item,
        part: &Path,
        offset: u64,
    ) -> Result<Option<Streams>, Step> {
        let reader = match self.open_source(&item.path, offset).await {
            Ok(reader) => reader,
            Err(error) => return refused(error),
        };
        let rest = self
            .size_first(item)
            .await
            .map(|size| size.saturating_sub(offset));
        let opened = match rest {
            Some(rest) => {
                self.dst
                    .open_write_sized(part, WriteMode::Append, rest)
                    .await
            }
            None => self.dst.open_write(part, WriteMode::Append).await,
        };
        match opened {
            Ok(writer) => Ok(Some(Streams {
                reader,
                writer,
                kept_first: self.kept_first(rest),
            })),
            Err(error) => refused(error),
        }
    }

    /// Where the part file of `item` continues: its length, when the source is unchanged, the
    /// part no longer than it and its tail the source's; else 0, from the start. A part that is
    /// a link is never continued (RC-080-70): writing through it would change the file it leads
    /// to; starting over removes the link ([`open_part`]).
    async fn resume_offset(&mut self, item: &Item, part: &Path) -> Result<u64, Step> {
        let existing = match self.dst.stat(part).await {
            Ok(existing) if !existing.is_dir_like() && !is_link(&existing) => existing,
            Ok(_) | Err(VfsError::NotFound { .. }) => return Ok(0),
            Err(error) => return Err(error.into()),
        };
        let now = self.src.stat(&item.path).await?;
        let mark = FileMark::new(&item.path, &item.entry, part, false);
        if !mark.unchanged(&now) {
            return Ok(0);
        }
        let offset = existing.size;
        if offset == 0 || offset > now.size {
            return Ok(0);
        }
        if self.tail_matches(&item.path, part, offset).await? {
            Ok(offset)
        } else {
            Ok(0)
        }
    }

    /// Whether the [`TAIL_CHECK`] bytes before `offset` are the same in source and part.
    async fn tail_matches(&self, source: &Path, part: &Path, offset: u64) -> Result<bool, Step> {
        let len = offset.min(TAIL_CHECK);
        let from = offset - len;
        let opened = self.open_source(source, from).await;
        let Some(theirs) = read_range(opened, source, len).await? else {
            return Ok(false);
        };
        let opened = self.dst.open_read_at(part, from).await;
        let Some(ours) = read_range(opened, part, len).await? else {
            return Ok(false);
        };
        Ok(theirs == ours)
    }

    /// After a lost connection (`why`): a growing wait and a new backend, or - the retries
    /// spent - a pause until the job is resumed, with `why` among its failures while it waits.
    /// A cancel meanwhile stops the job.
    pub(crate) async fn recover(&mut self, retries: &mut u32, why: Failure) -> Result<(), Step> {
        if *retries >= self.retry.attempts {
            *retries = 0;
            self.job.update(|snapshot| {
                snapshot.resumable = true;
                snapshot.failures.push(why);
            });
            if self.job.control.pause() {
                self.job.emit(JobChange::Paused);
            }
            let resumed = self.checkpoint().await;
            // Nothing else runs while the job is paused: the last failure is `why`.
            self.job.update(|snapshot| {
                snapshot.resumable = false;
                snapshot.failures.pop();
            });
            resumed?;
        } else {
            let wait = self.retry.wait(*retries);
            *retries += 1;
            self.job.control.or_cancel(tokio::time::sleep(wait)).await?;
            self.checkpoint().await?;
        }
        self.reconnect().await?;
        Ok(())
    }

    /// The job's server backends as the [`Reconnect`] hook has them now; one that cannot be had
    /// stays, and the next attempt fails and counts. One on another server ends the job.
    pub(crate) async fn reconnect(&mut self) -> Result<(), Stop> {
        let Some(hook) = self.reconnect.clone() else {
            return Ok(());
        };
        let began = self.servers.clone();
        let src_id = self.src_id.clone();
        if is_remote(&src_id)
            && let Some(vfs) = reopened(hook.as_ref(), &src_id, began.source.as_deref()).await?
        {
            self.src = vfs;
        }
        match self.dst_id.clone() {
            Some(dst_id) if dst_id == src_id => self.dst = Arc::clone(&self.src),
            Some(dst_id) if is_remote(&dst_id) => {
                let vfs = reopened(hook.as_ref(), &dst_id, began.target.as_deref()).await?;
                if let Some(vfs) = vfs {
                    self.dst = vfs;
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// Tells the store which file the job writes now: a file large enough to be worth resuming
    /// after a restart.
    async fn keep_mark(&self, item: &Item, placement: &Placement) {
        let (Some(store), Some(record)) = (&self.store, self.record) else {
            return;
        };
        if item.entry.size < MARK_MIN_BYTES {
            return;
        }
        let replace = placement.mode == WriteMode::Truncate;
        let mark = FileMark::new(&item.path, &item.entry, &placement.dest, replace);
        store.mark(record, &mark).await;
    }
}

/// Whether `entry` is a link: a part file under that name is not one this job wrote.
fn is_link(entry: &rc_vfs::Entry) -> bool {
    matches!(entry.kind, rc_vfs::EntryKind::Symlink { .. })
}

/// `None` for a refusal (the file starts over), the error for a lost connection.
fn refused<T>(error: VfsError) -> Result<Option<T>, Step> {
    let error = OpsError::from(error);
    if is_connection_lost(&error) {
        Err(error.into())
    } else {
        Ok(None)
    }
}

/// The next `len` bytes of `path` as it was `opened`; `None` when the backend refused or the file
/// is shorter. A lost connection is an error.
async fn read_range(
    opened: rc_vfs::Result<rc_vfs::ReadStream>,
    path: &Path,
    len: u64,
) -> Result<Option<Vec<u8>>, Step> {
    let stream = match opened {
        Ok(stream) => stream,
        Err(error) => return refused(error),
    };
    let mut bytes = Vec::with_capacity(usize::try_from(len).unwrap_or(0));
    match stream.take(len).read_to_end(&mut bytes).await {
        Ok(_) => Ok((bytes.len() as u64 == len).then_some(bytes)),
        Err(error) => refused(VfsError::from_io(error, path)),
    }
}

#[cfg(test)]
#[path = "resume_tests.rs"]
mod tests;
