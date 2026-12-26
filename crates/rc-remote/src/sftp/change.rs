//! Changing the tree: uploads, `MKDIR`, `RENAME`, `REMOVE`, `RMDIR` and `SETSTAT`.
//!
//! Version 3 answers "already exists", "is a directory" and "not empty" with a bare failure, so
//! each refusal is explained by looking at the path and its parent, as FTP does.

use std::{
    io::{self, SeekFrom},
    path::Path,
    sync::Arc,
    time::SystemTime,
};

use rc_vfs::{Entry, Result, SetAttributes, Settled, VfsError, WriteMode, WriteStream};
use russh_sftp::{
    client::error::Error,
    protocol::{FileAttributes, OpenFlags, Packet, StatusCode},
};
use tokio::io::AsyncSeekExt;

use super::{SftpVfs, error::is_vague, path::wire_path, stream::Settle, vfs::UPLOAD_MODE};
use crate::tree::{self, TreeOps};

/// OpenSSH's rename that replaces its target, as POSIX `rename` does; version "1".
pub(super) const POSIX_RENAME: &str = "posix-rename@openssh.com";

/// How many files of one folder a removal sends at once (RC-120-27), as many as a listing
/// resolves links at once: each `REMOVE` is a round trip of its own.
const REMOVALS_IN_FLIGHT: usize = 16;

/// The data of an extended request that names two paths: each a length and its bytes.
fn two_strings(first: &str, second: &str) -> Vec<u8> {
    let mut data = Vec::with_capacity(8 + first.len() + second.len());
    for text in [first, second] {
        // A wire path is far below 4 GiB; one that were not is refused as a bad message.
        let len = u32::try_from(text.len()).unwrap_or(u32::MAX);
        data.extend_from_slice(&len.to_be_bytes());
        data.extend_from_slice(text.as_bytes());
    }
    data
}

fn not_found(path: &Path) -> VfsError {
    VfsError::NotFound {
        path: path.to_path_buf(),
    }
}

/// `time` as SFTP version 3 carries it: whole seconds since 1970 in 32 bits.
fn unix_seconds(path: &Path, time: SystemTime) -> Result<u32> {
    time.duration_since(SystemTime::UNIX_EPOCH)
        .ok()
        .and_then(|since| u32::try_from(since.as_secs()).ok())
        .ok_or_else(|| VfsError::Unsupported {
            path: path.to_path_buf(),
            operation: "a time before 1970 or after 2106 over SFTP",
        })
}

impl SftpVfs {
    pub(super) async fn open_upload(&self, path: &Path, mode: WriteMode) -> Result<WriteStream> {
        let wire = wire_path(path)?;
        let flags = OpenFlags::WRITE
            | OpenFlags::CREATE
            | match mode {
                WriteMode::CreateNew => OpenFlags::EXCLUDE,
                WriteMode::Truncate => OpenFlags::TRUNCATE,
                WriteMode::Append => OpenFlags::APPEND,
            };
        // A file this upload creates - a new one, or the part it continues - gets its rights
        // once it is whole; one it truncates keeps its own (RC-080-67).
        let settle =
            (mode != WriteMode::Truncate && self.limits.upload_mode != UPLOAD_MODE).then(|| {
                Settle {
                    raw: Arc::clone(&self.raw),
                    wire: wire.clone(),
                    mode: self.limits.upload_mode,
                }
            });
        let mut file = match self.open_for_writing(wire, flags).await {
            Ok(file) => file,
            Err(error) => {
                let exclusive = mode == WriteMode::CreateNew;
                return Err(self.explain_create(path, error, exclusive).await);
            }
        };
        if mode == WriteMode::Append {
            // Writes go to explicit offsets; a server that ignores APPEND still continues here.
            file.seek(SeekFrom::End(0))
                .await
                .map_err(|error| VfsError::from_io(error, path))?;
        }
        Ok(Box::new(
            self.transfer_file(file, path).settling_with(settle),
        ))
    }

    /// As [`SftpVfs::open_upload`] of a new file as root, which gets its owner, rights and time
    /// over its handle before it is closed ([`TransferFile::closing_with`]).
    pub(super) async fn open_as_root(
        &self,
        path: &Path,
        settled: Settled<'_>,
    ) -> Result<WriteStream> {
        let replaced = match settled.replaces {
            Some(old) => self.probe(old).await?,
            None => None,
        };
        let mtime = settled
            .modified
            .and_then(|time| unix_seconds(path, time).ok());
        let mode = replaced
            .as_ref()
            .and_then(|old| old.permissions)
            // A copied set-user-id bit would make the file root's own.
            .or(settled.mode.map(|mode| mode & 0o777))
            .unwrap_or(self.limits.upload_mode);
        let owner = replaced.and_then(|old| Some((old.uid?, old.gid?)));
        let last = FileAttributes {
            uid: owner.map(|(uid, _)| uid),
            gid: owner.map(|(_, gid)| gid),
            permissions: Some(mode & 0o7777),
            atime: mtime,
            mtime,
            ..FileAttributes::empty()
        };
        let flags = OpenFlags::WRITE | OpenFlags::CREATE | OpenFlags::EXCLUDE;
        match self.open_for_writing(wire_path(path)?, flags).await {
            Ok(file) => Ok(Box::new(self.transfer_file(file, path).closing_with(last))),
            Err(error) => Err(self.explain_create(path, error, true).await),
        }
    }

    pub(super) async fn mkdir_one(&self, path: &Path) -> Result<()> {
        let wire = wire_path(path)?;
        match self.raw.mkdir(wire, FileAttributes::empty()).await {
            Ok(_) => Ok(()),
            Err(error) => Err(self.explain_create(path, error, true).await),
        }
    }

    /// Creates the missing directories from the top down ([`tree::mkdir_all`]).
    pub(super) async fn mkdir_all(&self, path: &Path) -> Result<()> {
        tree::mkdir_all(self, path).await
    }

    /// Why creating `path` failed; `exclusive` when an existing entry is the conflict (a new
    /// directory, `CreateNew`). Only a vague refusal is looked into.
    pub(super) async fn explain_create(
        &self,
        path: &Path,
        error: Error,
        exclusive: bool,
    ) -> VfsError {
        if !is_vague(&error) {
            return self.fail(error, path);
        }
        match self.probe_link(path).await {
            Ok(Some(_)) if exclusive => {
                return VfsError::AlreadyExists {
                    path: path.to_path_buf(),
                };
            }
            Ok(Some(attrs)) if attrs.is_dir() => {
                return VfsError::IsADirectory {
                    path: path.to_path_buf(),
                };
            }
            _ => {}
        }
        if let Some(parent) = path.parent() {
            match self.probe(parent).await {
                Ok(None) => return not_found(parent),
                Ok(Some(attrs)) if !attrs.is_dir() => {
                    return VfsError::NotADirectory {
                        path: parent.to_path_buf(),
                    };
                }
                _ => {}
            }
        }
        self.fail(error, path)
    }

    pub(super) async fn rename_entry(&self, from: &Path, to: &Path) -> Result<()> {
        let (wire_from, wire_to) = (wire_path(from)?, wire_path(to)?);
        let Err(error) = self.raw.rename(wire_from, wire_to).await else {
            return Ok(());
        };
        Err(self.explain_rename(from, to, error, false).await)
    }

    /// Renames `from` onto `to`, replacing a file there in one step, where the server offers
    /// `posix-rename@openssh.com` (OpenSSH does): the old file is never gone before the new one
    /// has its name. Another server gets the plain `RENAME`, which answers `AlreadyExists`.
    pub(super) async fn rename_onto(&self, from: &Path, to: &Path) -> Result<()> {
        if !self.offers.posix_rename {
            return self.rename_entry(from, to).await;
        }
        let (wire_from, wire_to) = (wire_path(from)?, wire_path(to)?);
        let request = two_strings(&wire_from, &wire_to);
        let error = match self.raw.extended(POSIX_RENAME, request).await {
            Ok(Packet::Status(status)) if status.status_code == StatusCode::Ok => return Ok(()),
            Ok(Packet::Status(status)) => Error::from(status),
            Ok(_) => Error::UnexpectedPacket,
            Err(error) => error,
        };
        Err(self.explain_rename(from, to, error, true).await)
    }

    /// Why renaming `from` to `to` failed; `replacing` when an entry at `to` is no conflict.
    async fn explain_rename(
        &self,
        from: &Path,
        to: &Path,
        error: Error,
        replacing: bool,
    ) -> VfsError {
        if let Ok(None) = self.probe_link(from).await {
            return not_found(from);
        }
        if let Some(parent) = to.parent()
            && let Ok(None) = self.probe(parent).await
        {
            return not_found(parent);
        }
        if !replacing
            && is_vague(&error)
            && let Ok(Some(_)) = self.probe_link(to).await
        {
            return VfsError::AlreadyExists {
                path: to.to_path_buf(),
            };
        }
        if is_vague(&error) && self.on_two_file_systems(from, to).await {
            return VfsError::Io {
                path: from.to_path_buf(),
                source: io::ErrorKind::CrossesDevices.into(),
            };
        }
        self.fail(error, from)
    }

    /// Whether `from` and `to` lie on two file systems of the server, between which nothing is
    /// renamed (RC-130-87): the server's answer to such a rename is a bare failure, and a move is to
    /// copy instead. Known only where the server tells its file systems apart (`statvfs@openssh.com`).
    async fn on_two_file_systems(&self, from: &Path, to: &Path) -> bool {
        let (Some(from), Some(to)) = (from.parent(), to.parent()) else {
            return false;
        };
        if !self.offers.statvfs || from == to {
            return false;
        }
        let (Ok(from), Ok(to)) = (wire_path(from), wire_path(to)) else {
            return false;
        };
        match tokio::join!(self.raw.statvfs(from), self.raw.statvfs(to)) {
            (Ok(from), Ok(to)) => from.fs_id != to.fs_id,
            _ => false,
        }
    }

    pub(super) async fn remove_one_file(&self, path: &Path) -> Result<()> {
        let wire = wire_path(path)?;
        let Err(error) = self.raw.remove(wire).await else {
            return Ok(());
        };
        Err(match self.probe_link(path).await {
            Ok(None) => not_found(path),
            Ok(Some(attrs)) if attrs.is_dir() => VfsError::IsADirectory {
                path: path.to_path_buf(),
            },
            Ok(Some(_)) | Err(_) => self.fail(error, path),
        })
    }

    pub(super) async fn remove_empty_dir(&self, path: &Path) -> Result<()> {
        let wire = wire_path(path)?;
        let Err(error) = self.raw.rmdir(wire).await else {
            return Ok(());
        };
        Err(match self.probe_link(path).await {
            Ok(None) => not_found(path),
            Ok(Some(attrs)) if !attrs.is_dir() => VfsError::NotADirectory {
                path: path.to_path_buf(),
            },
            Ok(Some(_)) => match self.list_dir(path, false).await {
                Ok(listed) if !listed.entries.is_empty() => VfsError::DirectoryNotEmpty {
                    path: path.to_path_buf(),
                },
                _ => self.fail(error, path),
            },
            Err(_) => self.fail(error, path),
        })
    }

    /// Removes a directory and everything below it ([`tree::remove_tree`]).
    pub(super) async fn remove_tree(&self, dir: &Path) -> Result<()> {
        tree::remove_tree(self, dir).await
    }

    /// Sets the modification time; the access time stays (version 3 sets both at once).
    pub(super) async fn set_modified(&self, path: &Path, modified: SystemTime) -> Result<()> {
        let mtime = unix_seconds(path, modified)?;
        let current = self.probe(path).await?.ok_or_else(|| not_found(path))?;
        let change = FileAttributes {
            atime: Some(current.atime.unwrap_or(mtime)),
            mtime: Some(mtime),
            ..FileAttributes::empty()
        };
        self.set_stat(path, change).await
    }

    /// A new mode, or the owner's write bit on or off for read-only.
    pub(super) async fn change_attributes(&self, path: &Path, change: SetAttributes) -> Result<()> {
        let Some(mode) = self.mode_of(path, change).await? else {
            return Ok(());
        };
        let change = FileAttributes {
            permissions: Some(mode),
            ..FileAttributes::empty()
        };
        self.set_stat(path, change).await
    }

    /// The time and the attributes of a file just written in one `SETSTAT` (RC-120-27): the
    /// access time is now instead of looked up first, and only read-only without a mode looks
    /// at the rights it changes. A server that refuses the two together is asked for each
    /// alone, so it keeps what it takes; the first refusal is the answer.
    pub(super) async fn set_both(
        &self,
        path: &Path,
        modified: Option<SystemTime>,
        change: SetAttributes,
    ) -> Result<()> {
        let mtime = match modified.map(|time| unix_seconds(path, time)).transpose() {
            Ok(mtime) => mtime,
            // A time SFTP cannot carry: the rights alone; their refusal is the answer if they
            // are refused, else the time's.
            Err(refused) => {
                self.change_attributes(path, change).await?;
                return Err(refused);
            }
        };
        let mode = self.mode_of(path, change).await?;
        if mtime.is_none() && mode.is_none() {
            // Nothing to set: no request.
            return Ok(());
        }
        let now = unix_seconds(path, SystemTime::now()).ok();
        let atime = mtime.map(|mtime| now.unwrap_or(mtime));
        let both = FileAttributes {
            atime,
            mtime,
            permissions: mode,
            ..FileAttributes::empty()
        };
        let error = match self.set_stat(path, both).await {
            Ok(()) => return Ok(()),
            Err(error @ VfsError::NotFound { .. }) => return Err(error),
            Err(error) if mtime.is_none() || mode.is_none() => return Err(error),
            Err(error) => error,
        };
        tracing::debug!(
            code = error.code(),
            "the server refused time and rights together; each alone"
        );
        let timed = FileAttributes {
            atime,
            mtime,
            ..FileAttributes::empty()
        };
        let rights = FileAttributes {
            permissions: mode,
            ..FileAttributes::empty()
        };
        let timed = self.set_stat(path, timed).await;
        let rights = self.set_stat(path, rights).await;
        timed.and(rights)
    }

    /// The mode `change` comes to: its own, or the rights there with the owner's write bit on or
    /// off for read-only; `None` when it changes none.
    async fn mode_of(&self, path: &Path, change: SetAttributes) -> Result<Option<u32>> {
        let mut mode = change.mode.map(|bits| bits & 0o7777);
        if let Some(readonly) = change.readonly {
            let base = match mode {
                Some(bits) => bits,
                None => {
                    let current = self.probe(path).await?.ok_or_else(|| not_found(path))?;
                    current.permissions.unwrap_or(0o644) & 0o7777
                }
            };
            mode = Some(if readonly {
                base & !0o200
            } else {
                base | 0o200
            });
        }
        Ok(mode)
    }

    async fn set_stat(&self, path: &Path, change: FileAttributes) -> Result<()> {
        let wire = wire_path(path)?;
        let Err(error) = self.raw.setstat(wire, change).await else {
            return Ok(());
        };
        Err(match self.probe_link(path).await {
            Ok(None) => not_found(path),
            Ok(Some(_)) | Err(_) => self.fail(error, path),
        })
    }
}

impl TreeOps for SftpVfs {
    const REMOVALS_AT_ONCE: usize = REMOVALS_IN_FLIGHT;

    async fn kind_of(&self, path: &Path) -> Result<Option<bool>> {
        Ok(self.probe(path).await?.map(|attrs| attrs.is_dir()))
    }

    async fn make_one_dir(&self, path: &Path) -> Result<()> {
        self.mkdir_one(path).await
    }

    async fn dir_listing(&self, dir: &Path) -> Result<Vec<Entry>> {
        Ok(self.list_dir(dir, false).await?.entries)
    }

    async fn remove_one(&self, path: &Path) -> Result<()> {
        self.remove_one_file(path).await
    }

    async fn remove_empty(&self, path: &Path) -> Result<()> {
        self.remove_empty_dir(path).await
    }
}

#[cfg(test)]
#[path = "change_tests.rs"]
mod tests;
