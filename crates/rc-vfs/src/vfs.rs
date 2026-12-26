//! The trait every backend implements.

use std::{path::Path, sync::Arc, time::SystemTime};

use async_trait::async_trait;
use tokio::{
    io::{AsyncRead, AsyncSeek, AsyncWrite},
    sync::mpsc::Sender,
};

use crate::{
    Capabilities, CopyWatch, Details, Entry, FileVersions, LinkKind, Listed, PropertyCapabilities,
    PropertyChange, Result, SetAttributes, TreeFeatures, VfsError,
};

/// [`Vfs::rename_no_replace`] for a backend that cannot refuse in the rename itself: `to` is
/// looked at, then renamed onto when nothing is there.
pub(crate) async fn rename_after_look<V: Vfs + ?Sized>(
    vfs: &V,
    from: &Path,
    to: &Path,
) -> Result<()> {
    match vfs.stat(to).await {
        Ok(_) => Err(VfsError::AlreadyExists {
            path: to.to_path_buf(),
        }),
        Err(VfsError::NotFound { .. }) => vfs.rename(from, to).await,
        Err(error) => Err(error),
    }
}

/// A file's contents as a stream.
pub type ReadStream = Box<dyn AsyncRead + Send + Unpin>;

/// What [`SeekStream`] is: a reader that can also seek.
pub trait ReadSeek: AsyncRead + AsyncSeek + Send + Unpin {}

impl<T: AsyncRead + AsyncSeek + Send + Unpin + ?Sized> ReadSeek for T {}

/// A file's contents with random access, for formats that read out of order (zip, 7z).
pub type SeekStream = Box<dyn ReadSeek>;

/// A file being written. Call `shutdown()` (`tokio::io::AsyncWriteExt`) before dropping it:
/// only then are the last bytes guaranteed to have reached the backend, and its error is the
/// one that reports a failed write.
pub type WriteStream = Box<dyn AsyncWrite + Send + Unpin>;

/// How [`Vfs::open_write`] treats a file that already exists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WriteMode {
    /// Create the file; fail with `AlreadyExists` when it exists. Conflicts surface here.
    CreateNew,
    /// Create the file, or empty an existing one.
    Truncate,
    /// Create the file, or continue at the end of an existing one (resuming a transfer).
    Append,
}

/// What a new file is given as it is closed ([`Vfs::open_settled`]).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Settled<'a> {
    /// The file it is about to replace, whose owner, group and rights it takes.
    pub replaces: Option<&'a Path>,
    /// Its rights where it replaces nothing.
    pub mode: Option<u32>,
    pub modified: Option<SystemTime>,
    /// Its size, where the backend has to know it before the first byte
    /// ([`Vfs::open_write_sized`]).
    pub size: Option<u64>,
}

/// One file system. Object safe: the engine holds backends as `Arc<dyn Vfs>`.
///
/// Every path is a path of this backend (the `path` of a [`crate::VfsPath`] whose backend is
/// this one). Errors are typed by kind ([`crate::VfsError`]), never by backend.
#[async_trait]
pub trait Vfs: Send + Sync {
    /// What this backend can do.
    fn capabilities(&self) -> Capabilities;

    /// What a plugin's tree takes (RC-120-41); `None` for every backend of rCommander's own, which
    /// takes all of it.
    fn tree_features(&self) -> Option<TreeFeatures> {
        None
    }

    /// The steps that act on one version of a file (RC-130-13); `None` for a backend that knows a
    /// file by its size and time alone. A backend with them may still not know a file's version.
    fn versions(&self) -> Option<&dyn FileVersions> {
        None
    }

    /// This backend for the calls a person at the window made: a plugin's tree may put its
    /// questions to them (RC-120-41). `None` for a backend that asks nothing - every one of
    /// rCommander's own - and for the one that already asks.
    fn attended(&self) -> Option<Arc<dyn Vfs>> {
        None
    }

    /// The entries of `dir`, without `.` and `..`, in no particular order.
    async fn list(&self, dir: &Path) -> Result<Vec<Entry>>;

    /// The entries of `dir` as [`Vfs::list`] has them, with how many names were left out: what a
    /// caller asks that takes a missing name for a missing file (RC-130-26). By default nothing
    /// is; a server's or a plugin's listing counts what it drops.
    async fn list_counted(&self, dir: &Path) -> Result<Listed> {
        Ok(self.list(dir).await?.into())
    }

    /// The entries of `dir` as [`Vfs::list`] has them, sent to `batches` as they arrive, so a
    /// panel shows the first ones of a long listing before its end (RC-060-02). Once the receiver
    /// is gone the listing stops early, without an error. The default sends the whole
    /// [`Vfs::list`] at once; a backend that reads a directory in blocks (SFTP) sends each block.
    async fn list_batches(&self, dir: &Path, batches: Sender<Vec<Entry>>) -> Result<()> {
        let entries = self.list(dir).await?;
        // A receiver that is gone wants nothing more.
        let _ = batches.send(entries).await;
        Ok(())
    }

    /// The entry at `path`. A symbolic link is described as the link, not followed.
    async fn stat(&self, path: &Path) -> Result<Entry>;

    /// Opens a file for reading from its start.
    async fn open_read(&self, path: &Path) -> Result<ReadStream>;

    /// Opens a file for reading from byte `offset`, to resume an interrupted transfer
    /// (RC-060-07). The default reads from the start only; any other offset is `Unsupported`, and
    /// the caller starts the file over.
    async fn open_read_at(&self, path: &Path, offset: u64) -> Result<ReadStream> {
        if offset == 0 {
            return self.open_read(path).await;
        }
        Err(VfsError::Unsupported {
            path: path.to_path_buf(),
            operation: "reading from an offset",
        })
    }

    /// Opens a file for reading with seeking, for formats that read out of order (zip and 7z
    /// archives). A backend that can only stream keeps this default: `Unsupported`.
    async fn open_read_seekable(&self, path: &Path) -> Result<SeekStream> {
        Err(VfsError::Unsupported {
            path: path.to_path_buf(),
            operation: "seeking in a file",
        })
    }

    /// Opens a file for writing; `mode` decides what happens to an existing one.
    async fn open_write(&self, path: &Path, mode: WriteMode) -> Result<WriteStream>;

    /// Opens a file for writing, like [`Vfs::open_write`], whose final size of `size` bytes is
    /// known before the first one (RC-110-16). A backend that must announce a file's size before
    /// its bytes - a portable device over MTP - streams it as it is written instead of keeping it
    /// whole first; such a stream fails a write past `size` and a `shutdown` short of it, and the
    /// file is not kept. The default is [`Vfs::open_write`], which ignores the size.
    async fn open_write_sized(
        &self,
        path: &Path,
        mode: WriteMode,
        _size: u64,
    ) -> Result<WriteStream> {
        self.open_write(path, mode).await
    }

    /// Copies the file `from` to `to`, a new file of this backend, through the operating
    /// system's own copy (RC-110-65): on the local backend `CopyFileExW` on Windows - within one
    /// share the server copies - and `copy_file_range` on Linux - a reflink where the file system
    /// has one. On an SSH server the server copies, where it offers `copy-data` (RC-130-87). Only the
    /// contents arrive (on Windows with the file's other streams): `to` gets no
    /// time and no attribute of `from`, as a file written through [`Vfs::open_write`] does not.
    /// `watch` sees the bytes as they go, holds the copy while it is paused and stops it once
    /// cancelled (`cancelled`). The length of `to` when done.
    ///
    /// `to` must not exist (`already_exists`). Whatever else fails, nothing is left at `to` - but where
    /// the connection to a server was lost, which only the caller can clear once it is back.
    /// `Unsupported` - the default, a file system, platform or server without such a call - says that
    /// the next file would fare no better: the caller streams the files instead.
    async fn copy_file(&self, from: &Path, _to: &Path, _watch: Arc<CopyWatch>) -> Result<u64> {
        Err(VfsError::Unsupported {
            path: from.to_path_buf(),
            operation: "copying through the operating system",
        })
    }

    /// Creates a directory; `recursive` creates missing parents too and accepts one that
    /// already exists.
    async fn mkdir(&self, path: &Path, recursive: bool) -> Result<()>;

    /// Renames or moves an entry within this backend. An existing file at `to` is replaced
    /// where the backend does so (the local one does); callers that must not overwrite use
    /// [`Vfs::rename_no_replace`].
    async fn rename(&self, from: &Path, to: &Path) -> Result<()>;

    /// Renames like [`Vfs::rename`], but never onto an existing entry: one at `to` is
    /// `AlreadyExists`, and nothing moves. By default `to` is looked at first, so an entry that
    /// appears between the look and the rename can still be replaced; the local backend
    /// overrides it with the file system's own rename that refuses (RC-080-56).
    async fn rename_no_replace(&self, from: &Path, to: &Path) -> Result<()> {
        rename_after_look(self, from, to).await
    }

    /// Whether a new file gets its owner, rights and time from [`Vfs::open_settled`], on its open
    /// handle, and never by its name afterwards: a server's files as root (RC-120-78), where a
    /// name in a folder another user may write could be a link to any file by then.
    fn settles_new_files(&self) -> bool {
        false
    }

    /// Creates `path`, never onto an existing entry, to be written and given what `settled` says
    /// as it is closed. By default it is [`Vfs::open_write`] - [`Vfs::open_write_sized`] where the
    /// size is known - and the rest of `settled` is left to the caller.
    async fn open_settled(&self, path: &Path, settled: Settled<'_>) -> Result<WriteStream> {
        match settled.size {
            Some(size) => {
                self.open_write_sized(path, WriteMode::CreateNew, size)
                    .await
            }
            None => self.open_write(path, WriteMode::CreateNew).await,
        }
    }

    /// Renames `from` onto `to` and replaces a file there in the same step, where the backend
    /// has a rename that does (RC-110-25): SFTP's `posix-rename@openssh.com`. By default it is
    /// [`Vfs::rename`], so a backend whose rename does not replace still answers
    /// `AlreadyExists` and the caller removes the target itself.
    async fn rename_replacing(&self, from: &Path, to: &Path) -> Result<()> {
        self.rename(from, to).await
    }

    /// Removes a file or a symbolic link (never its target).
    async fn remove_file(&self, path: &Path) -> Result<()>;

    /// Removes a directory; `recursive` removes its contents too, without following links.
    async fn remove_dir(&self, path: &Path, recursive: bool) -> Result<()>;

    /// Sets the modification time.
    async fn set_mtime(&self, path: &Path, modified: SystemTime) -> Result<()>;

    /// Changes permissions or attributes; a field the platform has no notion of fails with
    /// `Unsupported` before anything changes.
    async fn set_attributes(&self, path: &Path, change: SetAttributes) -> Result<()>;

    /// Gives a file just written the modification time `modified` (where given) and the
    /// attributes `change` (where it changes any), as a copy keeps its source's (RC-120-27).
    /// Both are tried, and the first refusal is returned. By default [`Vfs::set_mtime`], then
    /// [`Vfs::set_attributes`]; SFTP sends both in one `SETSTAT`, the access time set to now
    /// instead of looked up first.
    async fn set_mtime_and_attributes(
        &self,
        path: &Path,
        modified: Option<SystemTime>,
        change: SetAttributes,
    ) -> Result<()> {
        let timed = match modified {
            Some(modified) => self.set_mtime(path, modified).await,
            None => Ok(()),
        };
        let changed = if change == SetAttributes::default() {
            Ok(())
        } else {
            self.set_attributes(path, change).await
        };
        timed.and(changed)
    }

    /// Makes the file at `path` - its data, and its name in its folder - durable before the
    /// caller goes on, such as a move removing its source: a crash or a pulled drive after the
    /// copy returned may otherwise lose what was only in the page cache. Nothing by default: a
    /// server writes to its own disks.
    async fn sync(&self, _path: &Path) -> Result<()> {
        Ok(())
    }

    /// Bytes available to the user on the file system holding `path`; `None` when the
    /// backend cannot tell.
    async fn free_space(&self, _path: &Path) -> Result<Option<u64>> {
        Ok(None)
    }

    /// What the properties dialog can change here; nothing by default.
    fn property_capabilities(&self) -> PropertyCapabilities {
        PropertyCapabilities::NONE
    }

    /// Facts about the entry at `path` beyond its [`Entry`]; nothing known by default.
    async fn details(&self, _path: &Path) -> Result<Details> {
        Ok(Details::default())
    }

    /// [`Vfs::list`] with each entry's [`Details`], in one pass where the backend can: what a
    /// size count needs (bytes on disk, hard links). The default knows no details.
    async fn list_details(&self, dir: &Path) -> Result<Vec<(Entry, Details)>> {
        Ok(self
            .list(dir)
            .await?
            .into_iter()
            .map(|entry| (entry, Details::default()))
            .collect())
    }

    /// Changes attributes and times together. The default does what [`Vfs::set_attributes`]
    /// and [`Vfs::set_mtime`] do and refuses the Windows flags and the creation time, before
    /// anything changes.
    async fn set_properties(&self, path: &Path, change: PropertyChange) -> Result<()> {
        if change.touches_windows_flags() {
            return Err(VfsError::Unsupported {
                path: path.to_path_buf(),
                operation: "setting the hidden, system or archive attribute",
            });
        }
        if change.created.is_some() {
            return Err(VfsError::Unsupported {
                path: path.to_path_buf(),
                operation: "setting the creation time",
            });
        }
        if change.mode.is_some() || change.readonly.is_some() {
            let attributes = SetAttributes {
                mode: change.mode,
                readonly: change.readonly,
            };
            self.set_attributes(path, attributes).await?;
        }
        if let Some(modified) = change.modified {
            self.set_mtime(path, modified).await?;
        }
        Ok(())
    }

    /// Creates a link of `kind` at `link` that leads to `target`; never replaces an existing
    /// entry. A kind [`Vfs::property_capabilities`] does not list fails with `Unsupported`.
    async fn create_link(&self, link: &Path, _target: &Path, _kind: LinkKind) -> Result<()> {
        Err(VfsError::Unsupported {
            path: link.to_path_buf(),
            operation: "creating links",
        })
    }
}
