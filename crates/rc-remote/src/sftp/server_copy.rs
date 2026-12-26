//! A file copied by the server itself (RC-130-87): `copy-data`, which OpenSSH offers since 9.0,
//! copies a range of one open file into another. No contents cross the line, no command runs and
//! no file name meets a shell; the rights are those of every other access.
//!
//! - **In pieces.** `sftp-server` answers one request after another, so whatever else is asked on
//!   this channel - a listing - waits for the piece at work, and a piece the request timeout ran out
//!   on would look like a dead connection. A piece starts small and grows or shrinks with the time
//!   the last one took ([`Pace`]). Between two the [`CopyWatch`] is looked at: progress, pause,
//!   cancel. The whole file is never asked for at once (a length of 0).
//! - **The target** is created exclusively, so it is a file of its own and never the source under
//!   another name, and owner-only while it is written, as an upload is. It gets the upload's rights
//!   at its end, but never more than the watch allows.
//! - **The length** is held against the source: one that grew meanwhile is followed to its end, as a
//!   stream does; one that got shorter fails the copy, and the caller streams the file.
//! - **As root** (`root.rs`) there is no such copy: a new file gets its owner, rights and time over
//!   its open handle there ([`rc_vfs::Vfs::open_settled`]), and a copy is not told them.
//!
//! What it wrote is removed again unless the connection is gone: then the caller does that on a new
//! one. Nothing is asked of the old session any more, which could still carry it out later and hit
//! the file a second try made under the name.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

use rc_vfs::{CopyWatch, Result, VfsError};
use russh_sftp::{
    client::{RawSftpSession, error::Error},
    protocol::{FileAttributes, OpenFlags, Packet, SftpHandle, StatusCode},
};

use super::{
    SftpVfs,
    error::{SftpError, is_eof},
    path::wire_path,
    vfs::UPLOAD_MODE,
};

/// The extension's name; version "1".
pub(super) const COPY_DATA: &str = "copy-data";

/// A piece is a multiple of this, OpenSSH's own buffer, and never smaller.
const STEP: u64 = 64 * 1024;
/// The first piece of a file.
const FIRST_PIECE: u64 = 1 << 20;
/// The largest piece. A disk that drops from full speed to 2 MiB/s in the middle still answers
/// within the default request timeout.
const MAX_PIECE: u64 = 32 << 20;
/// The time a piece is to take on the server: what a listing waits at most for one copy.
const AIM: Duration = Duration::from_millis(250);

/// How large the next piece is.
#[derive(Debug)]
struct Pace {
    piece: u64,
    /// The quickest answer so far, taken for the way there and back: a slow line does not make a
    /// server slow.
    quickest: Duration,
}

impl Pace {
    fn new() -> Self {
        Self {
            piece: FIRST_PIECE,
            quickest: Duration::MAX,
        }
    }

    /// Any request was answered after `took`.
    fn answered(&mut self, took: Duration) {
        self.quickest = self.quickest.min(took);
    }

    /// A piece was copied after `took`: twice as much next where it took less than half the aim,
    /// proportionally less where it took longer than the aim.
    fn copied(&mut self, took: Duration) {
        self.answered(took);
        let work = took.saturating_sub(self.quickest);
        let next = if work < AIM / 2 {
            self.piece.saturating_mul(2)
        } else if work > AIM {
            let fitting = u128::from(self.piece) * AIM.as_micros() / work.as_micros();
            u64::try_from(fitting).unwrap_or(STEP)
        } else {
            self.piece
        };
        self.piece = (next / STEP * STEP).clamp(STEP, MAX_PIECE);
    }
}

/// The data of a `copy-data` request: `length` bytes of `from` at `offset` into `to` at the same
/// place (OpenSSH's `PROTOCOL`, 4.10).
fn request(from: &SftpHandle, offset: u64, length: u64, to: &SftpHandle) -> Vec<u8> {
    let mut data = Vec::with_capacity(32 + from.as_bytes().len() + to.as_bytes().len());
    let handle = |data: &mut Vec<u8>, handle: &SftpHandle| {
        // A handle has 256 bytes at most; a longer one is refused as a bad message.
        let len = u32::try_from(handle.as_bytes().len()).unwrap_or(u32::MAX);
        data.extend_from_slice(&len.to_be_bytes());
        data.extend_from_slice(handle.as_bytes());
    };
    handle(&mut data, from);
    data.extend_from_slice(&offset.to_be_bytes());
    data.extend_from_slice(&length.to_be_bytes());
    handle(&mut data, to);
    data.extend_from_slice(&offset.to_be_bytes());
    data
}

/// A file open on the server. Let go - its copy given up in the middle - it is closed, and what the
/// copy made is removed, in a task of its own.
struct OpenFile {
    raw: Arc<RawSftpSession>,
    path: PathBuf,
    handle: SftpHandle,
    open: bool,
    /// The name of a file this copy made and has not finished.
    made: Option<String>,
}

impl OpenFile {
    async fn close(&mut self) -> std::result::Result<(), Error> {
        if !std::mem::take(&mut self.open) {
            return Ok(());
        }
        self.raw.close(self.handle.clone()).await.map(|_| ())
    }

    /// The file stays: it is whole, or the caller's to remove.
    fn leave(&mut self) {
        self.made = None;
    }

    /// Closes the file and removes what this copy made.
    async fn remove(&mut self) {
        // A file that is to go may as well fail to close.
        let _ = self.close().await;
        if let Some(wire) = self.made.take()
            && self.raw.remove(wire).await.is_err()
        {
            tracing::debug!("the start of a server's own copy could not be removed");
        }
    }
}

impl Drop for OpenFile {
    fn drop(&mut self) {
        let made = self.made.take();
        if !self.open && made.is_none() {
            return;
        }
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let (raw, handle, open) = (Arc::clone(&self.raw), self.handle.clone(), self.open);
        runtime.spawn(async move {
            // Nobody waits for either answer any more.
            if open {
                let _ = raw.close(handle).await;
            }
            if let Some(wire) = made {
                let _ = raw.remove(wire).await;
            }
        });
    }
}

fn changed(path: &Path, what: &'static str) -> VfsError {
    VfsError::Io {
        path: path.to_path_buf(),
        source: std::io::Error::other(what),
    }
}

fn not_here(path: &Path) -> VfsError {
    VfsError::Unsupported {
        path: path.to_path_buf(),
        operation: "copying on the SFTP server itself",
    }
}

impl SftpVfs {
    /// [`rc_vfs::Vfs::copy_file`] by the server. `Unsupported` where it does not offer that, or
    /// refuses the first piece of a file: the caller need not ask for the next file either.
    pub(super) async fn copy_on_server(
        &self,
        from: &Path,
        to: &Path,
        watch: &CopyWatch,
    ) -> Result<u64> {
        if self.root || !self.offers.copy_data {
            return Err(not_here(from));
        }
        let (wire_from, wire_to) = (wire_path(from)?, wire_path(to)?);
        let mut pace = Pace::new();
        let asked = Instant::now();
        let reading = self
            .raw
            .open(wire_from, OpenFlags::READ, FileAttributes::empty());
        let opened = match self.unless_gone(reading).await {
            Ok(opened) => opened,
            Err(error) => return Err(self.fail(error, from)),
        };
        pace.answered(asked.elapsed());
        let mut source = self.open_file_of(from, opened.handle, None);
        let size = self.regular_size(&source).await?;

        let flags = OpenFlags::WRITE | OpenFlags::CREATE | OpenFlags::EXCLUDE;
        let owner_only = FileAttributes {
            permissions: Some(UPLOAD_MODE),
            ..FileAttributes::empty()
        };
        let creating = self.raw.open(wire_to.clone(), flags, owner_only);
        let opened = match self.unless_gone(creating).await {
            Ok(opened) => opened,
            Err(error) => return Err(self.explain_create(to, error, true).await),
        };
        let mut target = self.open_file_of(to, opened.handle, Some(wire_to));

        let mut copied = self.copy_pieces(&source, &target, size, pace, watch).await;
        if copied.is_ok() {
            self.give_rights(&target, watch).await;
            if let Err(error) = target.close().await {
                copied = Err(self.fail(error, to));
            }
        }
        if copied.is_ok() || self.is_closed() {
            target.leave();
        } else {
            target.remove().await;
        }
        if !self.is_closed() {
            // Only read: how it closes changes nothing.
            let _ = source.close().await;
        }
        copied
    }

    fn open_file_of(&self, path: &Path, handle: SftpHandle, made: Option<String>) -> OpenFile {
        OpenFile {
            raw: Arc::clone(&self.raw),
            path: path.to_path_buf(),
            handle,
            open: true,
            made,
        }
    }

    /// Copies `source`, of `size` bytes when it was opened, piece by piece to its end; the bytes
    /// copied, which are the length of `target`.
    async fn copy_pieces(
        &self,
        source: &OpenFile,
        target: &OpenFile,
        mut size: u64,
        mut pace: Pace,
        watch: &CopyWatch,
    ) -> Result<u64> {
        let mut done = 0_u64;
        loop {
            while done < size {
                if !watch.may_go_on().await {
                    return Err(VfsError::Cancelled {
                        path: source.path.clone(),
                    });
                }
                let length = pace.piece.min(size - done);
                let data = request(&source.handle, done, length, &target.handle);
                let asked = Instant::now();
                let answer = self.unless_gone(self.raw.extended(COPY_DATA, data)).await;
                let error = match answer {
                    Ok(Packet::Status(status)) if status.status_code == StatusCode::Ok => {
                        pace.copied(asked.elapsed());
                        done += length;
                        watch.report(done);
                        continue;
                    }
                    Ok(Packet::Status(status)) => Error::from(status),
                    Ok(_) => Error::UnexpectedPacket,
                    Err(error) => error,
                };
                return Err(self.piece_failed(error, &source.path, done));
            }
            let (now, written) = tokio::join!(self.size_of(source), self.size_of(target));
            let now = now?;
            if written? != done {
                return Err(changed(
                    &target.path,
                    "the server's copy does not have the length of what was copied",
                ));
            }
            if now <= done {
                return Ok(done);
            }
            // Written to meanwhile: a stream too would read on to the new end.
            size = now;
        }
    }

    /// The error of a piece the server did not copy, `done` bytes being copied before it.
    fn piece_failed(&self, error: Error, path: &Path, done: u64) -> VfsError {
        if is_eof(&error) {
            return changed(path, "the file got shorter while the server copied it");
        }
        let session = SftpError::of_client(&error, self.limits.request_secs()).is_some();
        if done == 0 && !session {
            tracing::debug!("the server offers copy-data and refused it: {error}");
            return not_here(path);
        }
        self.fail(error, path)
    }

    /// The size of the open file to copy; a folder is refused, and a server that names no size has
    /// its file streamed.
    async fn regular_size(&self, file: &OpenFile) -> Result<u64> {
        let attrs = self.attrs_of(file).await?;
        if attrs.is_dir() {
            return Err(VfsError::IsADirectory {
                path: file.path.clone(),
            });
        }
        attrs.size.ok_or_else(|| not_here(&file.path))
    }

    async fn size_of(&self, file: &OpenFile) -> Result<u64> {
        let attrs = self.attrs_of(file).await?;
        attrs.size.ok_or_else(|| not_here(&file.path))
    }

    /// `FSTAT`: of the open file, whatever its name leads to by now.
    async fn attrs_of(&self, file: &OpenFile) -> Result<FileAttributes> {
        match self.unless_gone(self.raw.fstat(file.handle.clone())).await {
            Ok(found) => Ok(found.attrs),
            Err(error) => Err(self.fail(error, &file.path)),
        }
    }

    /// The rights a completed upload gets, over the open handle, as far as the watch lets the new
    /// file have them: one only its owner reads is not readable by others until the caller has
    /// given it its source's rights. Refused, it stays owner-only, the safe side.
    async fn give_rights(&self, target: &OpenFile, watch: &CopyWatch) {
        let mode = self.limits.upload_mode & watch.new_file_mode();
        if mode == UPLOAD_MODE {
            return;
        }
        let rights = FileAttributes {
            permissions: Some(mode),
            ..FileAttributes::empty()
        };
        let given = self.raw.fsetstat(target.handle.clone(), rights);
        if self.unless_gone(given).await.is_err() {
            tracing::warn!("the server kept its own copy owner-only: it refused the rights");
        }
    }
}

#[cfg(test)]
#[path = "server_copy_tests.rs"]
mod tests;
