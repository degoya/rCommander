//! The local backend: the machine's own drives, network shares and - on Windows - WSL
//! distributions, which are UNC shares (`\\wsl.localhost\<distro>\...`).
//!
//! Every path goes through [`long_path`] before it reaches the file system, so Windows does not
//! stop at 260 characters; errors carry the path as the caller gave it. Listing and `stat` run
//! as one blocking task each: a directory of 100 000 entries is one task, not one per entry.

mod batches;
pub(crate) mod cloud;
mod describe;
mod link_target;
mod links;
#[cfg(any(windows, test))]
mod reparse;
pub(crate) mod space;
mod system_copy;
#[cfg(not(windows))]
mod unix;
#[cfg(windows)]
mod windows;

#[cfg(not(windows))]
use unix as platform;
#[cfg(windows)]
use windows as platform;

use std::{
    io,
    path::{Path, PathBuf},
    sync::Arc,
    time::SystemTime,
};

use async_trait::async_trait;
use tokio::{io::AsyncSeekExt, sync::mpsc::Sender};

use crate::{
    Capabilities, CopyWatch, Details, Entry, LinkKind, PropertyCapabilities, PropertyChange,
    ReadStream, Result, SeekStream, SetAttributes, Vfs, VfsError, WriteMode, WriteStream,
    copy_watch::StopOnDrop, long_path, work::blocking,
};

/// The local file system.
#[derive(Debug, Default, Clone, Copy)]
pub struct LocalFs;

impl LocalFs {
    #[must_use]
    pub fn new() -> Self {
        Self
    }
}

/// The process's umask, the permission bits a new file of this process does not get: what a file
/// from a server or an archive is held to as well (`rc-ops`, RC-080-70). 0 where there is none
/// (Windows).
#[must_use]
pub fn umask() -> u32 {
    #[cfg(unix)]
    {
        unix::umask()
    }
    #[cfg(not(unix))]
    {
        0
    }
}

/// The name blocking work of this backend is logged under when it panics.
const WORK: &str = "vfs.local_work";

/// Maps an I/O error to the caller's spelling of the path.
fn io_err(path: &Path) -> impl FnOnce(io::Error) -> VfsError + '_ {
    move |error| VfsError::from_io(error, path)
}

/// Opens a file for reading; a directory is `IsADirectory`. The open and the look at what was
/// opened are one task on the blocking pool, not one each (RC-120-27).
async fn open_file(path: &Path) -> Result<tokio::fs::File> {
    let (real, shown) = (long_path(path), path.to_path_buf());
    let file = blocking(WORK, path, move || open_std(&real, &shown)).await?;
    Ok(tokio::fs::File::from_std(file))
}

/// [`open_file`] on the blocking pool: `real` opened, its errors naming `shown`.
fn open_std(real: &Path, shown: &Path) -> Result<std::fs::File> {
    let is_a_directory = || VfsError::IsADirectory {
        path: shown.to_path_buf(),
    };
    let file = match std::fs::File::open(real) {
        Ok(file) => file,
        // Windows opens no directory as a file and says "access denied" (code 5), not what it
        // is: the kind decides, so a directory is `IsADirectory` here as everywhere.
        Err(error) if error.kind() == io::ErrorKind::PermissionDenied => {
            let is_dir = std::fs::metadata(real).is_ok_and(|meta| meta.is_dir());
            return Err(if is_dir {
                is_a_directory()
            } else {
                VfsError::from_io(error, shown)
            });
        }
        Err(error) => return Err(VfsError::from_io(error, shown)),
    };
    if file.metadata().map_err(io_err(shown))?.is_dir() {
        return Err(is_a_directory());
    }
    Ok(file)
}

#[async_trait]
impl Vfs for LocalFs {
    fn capabilities(&self) -> Capabilities {
        Capabilities {
            rename_across_dirs: true,
            symlinks: true,
            case_sensitive: cfg!(not(any(windows, target_os = "macos"))),
            unix_mode: cfg!(unix),
            set_mtime: true,
            free_space: true,
        }
    }

    async fn list(&self, dir: &Path) -> Result<Vec<Entry>> {
        let shown = dir.to_path_buf();
        blocking(WORK, dir, move || describe::list(&shown)).await
    }

    /// In parts of about 4096 entries as they are read (`batches.rs`, RC-110-66).
    async fn list_batches(&self, dir: &Path, parts: Sender<Vec<Entry>>) -> Result<()> {
        batches::list_batches(dir, parts).await
    }

    async fn stat(&self, path: &Path) -> Result<Entry> {
        let shown = path.to_path_buf();
        blocking(WORK, path, move || describe::stat(&shown)).await
    }

    async fn open_read(&self, path: &Path) -> Result<ReadStream> {
        Ok(Box::new(open_file(path).await?))
    }

    async fn open_read_at(&self, path: &Path, offset: u64) -> Result<ReadStream> {
        let mut file = open_file(path).await?;
        if offset > 0 {
            file.seek(io::SeekFrom::Start(offset))
                .await
                .map_err(io_err(path))?;
        }
        Ok(Box::new(file))
    }

    async fn open_read_seekable(&self, path: &Path) -> Result<SeekStream> {
        Ok(Box::new(open_file(path).await?))
    }

    async fn open_write(&self, path: &Path, mode: WriteMode) -> Result<WriteStream> {
        let mut options = tokio::fs::OpenOptions::new();
        match mode {
            WriteMode::CreateNew => options.write(true).create_new(true),
            WriteMode::Truncate => options.write(true).create(true).truncate(true),
            WriteMode::Append => options.append(true).create(true),
        };
        // A part file continued is never a link put in its place: appending does not follow
        // one (RC-080-70), the resume starts the file over instead.
        #[cfg(unix)]
        if mode == WriteMode::Append {
            options.custom_flags(nix::libc::O_NOFOLLOW);
        }
        let file = options.open(long_path(path)).await.map_err(io_err(path))?;
        Ok(Box::new(file))
    }

    /// On Unix the file is made with no more rights than `settled` names (RC-120-95): the part of
    /// a file only its owner reads is not readable by others meanwhile. The rights themselves
    /// and the time are the caller's to set.
    #[cfg(unix)]
    async fn open_settled(&self, path: &Path, settled: crate::Settled<'_>) -> Result<WriteStream> {
        let file = tokio::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(crate::copy_watch::new_file_mode(settled.mode))
            .open(long_path(path))
            .await
            .map_err(io_err(path))?;
        Ok(Box::new(file))
    }

    /// The system's own copy on a blocking thread (`local/system_copy.rs`, RC-110-65). Dropped
    /// before its end, the call stops the copy, which removes what it wrote.
    async fn copy_file(&self, from: &Path, to: &Path, watch: Arc<CopyWatch>) -> Result<u64> {
        let (real_from, real_to) = (long_path(from), long_path(to));
        let stop = StopOnDrop::new(&watch);
        let ended = Arc::clone(&watch);
        let copied = blocking(WORK, from, move || {
            Ok(system_copy::copy(&real_from, &real_to, &watch))
        })
        .await;
        stop.done();
        match copied? {
            Ok(length) => Ok(length),
            Err(_) if ended.is_cancelled() => Err(VfsError::Cancelled {
                path: from.to_path_buf(),
            }),
            // The target is the side an existing file refuses.
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                Err(VfsError::from_io(error, to))
            }
            Err(error) => Err(VfsError::from_io(error, from)),
        }
    }

    async fn mkdir(&self, path: &Path, recursive: bool) -> Result<()> {
        let real = long_path(path);
        let made = if recursive {
            tokio::fs::create_dir_all(real).await
        } else {
            tokio::fs::create_dir(real).await
        };
        made.map_err(io_err(path))
    }

    async fn rename(&self, from: &Path, to: &Path) -> Result<()> {
        tokio::fs::rename(long_path(from), long_path(to))
            .await
            .map_err(io_err(from))
    }

    /// `fsync` of the file and, on Unix, of its folder, which makes a rename into it durable;
    /// Windows flushes the file (`FlushFileBuffers`) and journals the rename itself.
    async fn sync(&self, path: &Path) -> Result<()> {
        let real = long_path(path);
        let shown = path.to_path_buf();
        blocking(WORK, path, move || {
            let synced = (|| -> io::Result<()> {
                // Unix syncs through any descriptor of the file; Windows' flush needs write
                // access.
                let file = match std::fs::OpenOptions::new()
                    .read(true)
                    .write(cfg!(windows))
                    .open(&real)
                {
                    Ok(file) => file,
                    // A copy that kept its source's read-only attribute opens for reading only
                    // on Windows: it is left to the system's lazy writer, as before the flush
                    // existed, rather than failing the move.
                    Err(error) if left_unflushed(&error, cfg!(windows), || read_only(&real)) => {
                        return Ok(());
                    }
                    Err(error) => return Err(error),
                };
                file.sync_all()?;
                #[cfg(unix)]
                if let Some(folder) = real
                    .parent()
                    .filter(|folder| !folder.as_os_str().is_empty())
                {
                    std::fs::File::open(folder)?.sync_all()?;
                }
                Ok(())
            })();
            synced.map_err(|error| VfsError::from_io(error, &shown))
        })
        .await
    }

    /// One call that refuses an existing `to` (Linux `renameat2` with `RENAME_NOREPLACE`,
    /// Windows `MoveFileExW` without `MOVEFILE_REPLACE_EXISTING`); a file system without it
    /// (drvfs, 9p, an older kernel) gets the look first.
    async fn rename_no_replace(&self, from: &Path, to: &Path) -> Result<()> {
        let (real_from, real_to) = (long_path(from), long_path(to));
        let renamed = blocking(WORK, from, move || {
            Ok(platform::rename_no_replace(&real_from, &real_to))
        })
        .await?;
        match renamed {
            Some(Ok(())) => Ok(()),
            Some(Err(error)) if error.kind() == io::ErrorKind::AlreadyExists => {
                Err(VfsError::AlreadyExists {
                    path: to.to_path_buf(),
                })
            }
            Some(Err(error)) => Err(VfsError::from_io(error, from)),
            None => crate::vfs::rename_after_look(self, from, to).await,
        }
    }

    async fn remove_file(&self, path: &Path) -> Result<()> {
        let shown = path.to_path_buf();
        blocking(WORK, path, move || {
            platform::remove_file(&long_path(&shown)).map_err(io_err(&shown))
        })
        .await
    }

    async fn remove_dir(&self, path: &Path, recursive: bool) -> Result<()> {
        let real = long_path(path);
        let removed = if recursive {
            tokio::fs::remove_dir_all(real).await
        } else {
            tokio::fs::remove_dir(real).await
        };
        removed.map_err(io_err(path))
    }

    async fn set_mtime(&self, path: &Path, modified: SystemTime) -> Result<()> {
        let shown = path.to_path_buf();
        blocking(WORK, path, move || {
            // Follows a link, as before; the access time stays. On Windows std opens with
            // backup semantics, so a folder's time is set too.
            std::fs::set_times(
                long_path(&shown),
                std::fs::FileTimes::new().set_modified(modified),
            )
            .map_err(io_err(&shown))
        })
        .await
    }

    async fn set_attributes(&self, path: &Path, change: SetAttributes) -> Result<()> {
        let shown: PathBuf = path.to_path_buf();
        blocking(WORK, path, move || platform::set_attributes(&shown, change)).await
    }

    async fn free_space(&self, path: &Path) -> Result<Option<u64>> {
        let shown = path.to_path_buf();
        blocking(WORK, path, move || {
            space::disk_space(&long_path(&shown))
                .map(|(available, _total)| Some(available))
                .map_err(io_err(&shown))
        })
        .await
    }

    fn property_capabilities(&self) -> PropertyCapabilities {
        platform::CAPABILITIES
    }

    async fn details(&self, path: &Path) -> Result<Details> {
        let shown = path.to_path_buf();
        blocking(WORK, path, move || describe::details(&shown)).await
    }

    async fn list_details(&self, dir: &Path) -> Result<Vec<(Entry, Details)>> {
        let shown = dir.to_path_buf();
        blocking(WORK, dir, move || describe::list_details(&shown)).await
    }

    async fn set_properties(&self, path: &Path, change: PropertyChange) -> Result<()> {
        let shown = path.to_path_buf();
        blocking(WORK, path, move || platform::set_properties(&shown, change)).await
    }

    async fn create_link(&self, link: &Path, target: &Path, kind: LinkKind) -> Result<()> {
        let (shown, target) = (link.to_path_buf(), target.to_path_buf());
        blocking(WORK, link, move || {
            links::create_link(&shown, &target, kind)
        })
        .await
    }
}

/// Whether a file that could not be opened for its flush goes without one: on Windows, where
/// the flush needs write access, a file whose read-only attribute refuses it. Any other refusal
/// is the caller's error - a move must not go on and remove its source (RC-110-26).
fn left_unflushed(error: &io::Error, windows: bool, read_only: impl FnOnce() -> bool) -> bool {
    windows && error.kind() == io::ErrorKind::PermissionDenied && read_only()
}

/// Whether the file at `real` carries the read-only attribute; `false` when that cannot be read.
fn read_only(real: &Path) -> bool {
    std::fs::metadata(real).is_ok_and(|found| found.permissions().readonly())
}

#[cfg(test)]
#[path = "local_tests.rs"]
mod tests;
