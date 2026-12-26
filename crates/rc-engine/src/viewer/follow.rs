//! Following a file that grows, a log being written (RC-130-86): one [`Follower::step`] at a
//! time asks for the file's size and reads what was added, never the whole file.
//!
//! A follower holds a [`FileWindow`] of the size it knows and the last [`PRINT_BYTES`] bytes of
//! it. A step that finds the file changed reads from those bytes on: are they still where they
//! were, the file grew and the window moves on with its cache; are they not, or is the file
//! shorter, another file lies at the path (a rotation, a truncated log) and the follower starts
//! over on it. A window never changes once made: a search or a page being read keeps the one it
//! began with.
//!
//! What a step cannot see: a file replaced by one of the same size and the same modification
//! time, and one whose bytes at the known end are the same as before.
//!
//! The caller makes the steps one after the other and gives each the backend open then
//! ([`crate::Engine::vfs_to_follow`]), which never logs in; [`Trouble`] says what a failed step
//! means.

use std::{path::PathBuf, sync::Arc};

use rc_remote::ftp::FtpError;
use rc_vfs::{Entry, Vfs, VfsError};
use tokio::io::AsyncReadExt as _;

use super::{FileWindow, source::viewable};
use crate::EngineError;

/// How many bytes before the known end tell the file from another one at its path.
pub const PRINT_BYTES: usize = 1024;

/// The most a step reads of what was added. Of a larger growth it reads the end; the rest is
/// read where the view goes there, as in any file.
pub const MAX_GROWTH: u64 = 1024 * 1024;

/// A file being followed, as the last step found it.
#[derive(Debug, Clone)]
pub struct Follower {
    window: Arc<FileWindow>,
    /// The last bytes of the window, at most [`PRINT_BYTES`].
    print: Vec<u8>,
}

/// What a step found.
#[derive(Debug)]
pub enum Followed {
    /// Nothing new.
    Same,
    /// The file is longer, was touched, or is read through a new session of its server.
    Grown(Follower),
    /// The file was shortened or replaced: this is the one there now.
    Restarted(Follower),
}

/// What a failed step means for following the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trouble {
    /// The file is not there now; a rotation makes it again.
    Missing,
    /// Its drive or server does not answer now; asked again, more and more rarely.
    Lost,
    /// Asking again helps nothing, or would log in again and again: following ends.
    Final,
}

impl Trouble {
    /// What `error` of a step, or of [`crate::Engine::vfs_to_follow`], means.
    #[must_use]
    pub fn of(error: &EngineError) -> Self {
        let EngineError::Vfs(error) = error else {
            return Self::Lost;
        };
        // The FTP backend logs in by itself where its connection went away. A server that
        // refuses that must not be asked every few seconds: accounts get locked for it.
        if let Some(session) = FtpError::from_vfs(error) {
            return match session {
                FtpError::Connect(_) | FtpError::Timeout => Self::Lost,
                _ => Self::Final,
            };
        }
        match error {
            VfsError::NotFound { .. } => Self::Missing,
            VfsError::IsADirectory { .. }
            | VfsError::NotADirectory { .. }
            | VfsError::InvalidPath { .. }
            | VfsError::Unsupported { .. } => Self::Final,
            _ => Self::Lost,
        }
    }
}

impl Follower {
    /// The file at `path` as it is now, with its last bytes read.
    ///
    /// # Errors
    ///
    /// As [`FileWindow::open`]; `unsupported` where the backend reaches the end of a file only
    /// by reading all of it.
    pub async fn open(vfs: Arc<dyn Vfs>, path: impl Into<PathBuf>) -> Result<Self, VfsError> {
        let path = path.into();
        let entry = vfs.stat(&path).await?;
        Self::over(vfs, path, &entry).await
    }

    async fn over(vfs: Arc<dyn Vfs>, path: PathBuf, entry: &Entry) -> Result<Self, VfsError> {
        viewable(&path, entry)?;
        let window = FileWindow::over(vfs, path, entry);
        let from = window.size().saturating_sub(PRINT_BYTES as u64);
        let bytes = read_on(&window, from, PRINT_BYTES as u64 + MAX_GROWTH).await?;
        let size = window.size().min(from + bytes.len() as u64);
        Ok(Self::at(window, None, from, &bytes, size))
    }

    /// The follower of `window`, `size` bytes long, whose end `bytes`, read at `from`, reach.
    fn at(
        window: FileWindow,
        before: Option<&FileWindow>,
        from: u64,
        bytes: &[u8],
        size: u64,
    ) -> Self {
        let known = usize::try_from(size.saturating_sub(from))
            .unwrap_or(usize::MAX)
            .min(bytes.len());
        let bytes = &bytes[..known];
        let print = bytes[known.saturating_sub(PRINT_BYTES)..].to_vec();
        let window = window.filled(before, from, bytes, size);
        Self {
            window: Arc::new(window),
            print,
        }
    }

    /// The file as the last step found it, for the views to read.
    #[must_use]
    pub fn window(&self) -> &Arc<FileWindow> {
        &self.window
    }

    /// Looks at the file again through `vfs`: one question for its size, and one read when that
    /// or its modification time changed.
    ///
    /// # Errors
    ///
    /// The file is gone (`not_found`) or cannot be read; this follower stays as good as it was.
    pub async fn step(&self, vfs: Arc<dyn Vfs>) -> Result<Followed, VfsError> {
        let known = &*self.window;
        let entry = vfs.stat(known.path()).await?;
        viewable(known.path(), &entry)?;
        if entry.size == known.size() && entry.modified == known.modified() {
            if known.reads_through(&vfs) {
                return Ok(Followed::Same);
            }
            return Ok(Followed::Grown(Self {
                window: Arc::new(known.moved_on(vfs, &entry)),
                print: self.print.clone(),
            }));
        }
        if entry.size < known.size() {
            return self.start_over(vfs, &entry).await;
        }
        let print_at = known.size() - self.print.len() as u64;
        let growth = entry.size - known.size();
        let next = known.moved_on(Arc::clone(&vfs), &entry);
        // On to the end of the file, also past the size just told: an FTP transfer that is not
        // read to its end costs its connection. Of a large growth the known end comes alone.
        let print = self.print.len();
        let most = if growth > MAX_GROWTH {
            print as u64
        } else {
            print as u64 + growth + MAX_GROWTH
        };
        let read = read_on(&next, print_at, most).await?;
        match read.get(..print) {
            // Shorter again since it told its size: the next step sees by how much.
            None => return Ok(Followed::Same),
            Some(found) if found != self.print => return self.start_over(vfs, &entry).await,
            Some(_) => {}
        }
        let (from, bytes) = if growth > MAX_GROWTH {
            let from = entry.size - MAX_GROWTH;
            (from, read_on(&next, from, 2 * MAX_GROWTH).await?)
        } else {
            (print_at, read)
        };
        let size = entry.size.min(from + bytes.len() as u64);
        if size < known.size() {
            return Ok(Followed::Same);
        }
        Ok(Followed::Grown(Self::at(
            next,
            Some(known),
            from,
            &bytes,
            size,
        )))
    }

    async fn start_over(&self, vfs: Arc<dyn Vfs>, entry: &Entry) -> Result<Followed, VfsError> {
        let path = self.window.path().to_path_buf();
        Self::over(vfs, path, entry).await.map(Followed::Restarted)
    }
}

/// Up to `most` bytes of the file from `offset` to its end.
async fn read_on(window: &FileWindow, offset: u64, most: u64) -> Result<Vec<u8>, VfsError> {
    let Some(stream) = window.started_at(offset).await? else {
        return Err(VfsError::Unsupported {
            path: window.path().to_path_buf(),
            operation: "reading the end of a file without the rest",
        });
    };
    let mut bytes = Vec::new();
    stream
        .take(most)
        .read_to_end(&mut bytes)
        .await
        .map_err(|error| VfsError::from_io(error, window.path()))?;
    Ok(bytes)
}

#[cfg(test)]
#[path = "follow_tests.rs"]
mod tests;
