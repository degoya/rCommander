//! The version of a file, where a backend knows one (RC-130-13): a plugin's tree whose plugin tells
//! versions apart, such as object storage by its `ETag`. Everything else has a size and a time,
//! which a file replaced by one of the same size within the same second passes.
//!
//! Whoever reads a file, removes it or puts another in its place asks for its version once and
//! names it with every step after: the backend does the step to that version or not at all, and
//! fails with [`FILE_CHANGED`] while another one is there. Asking again before a step would not do,
//! since the file can be replaced twice in between.

use std::{fmt, path::Path, sync::Arc};

use async_trait::async_trait;

use crate::{ReadStream, Result, VfsError, WriteStream};

/// The code of a step refused because another version of the file is there, or that the file was
/// seen to change while it was read ([`VfsError::Plugin`]).
pub const FILE_CHANGED: &str = "plugin_file_changed";

/// Which version of a file: the backend's own token, equal while the file is the same. It says
/// nothing else - no order, no checksum - and no log or error shows it, so there is no `Display`
/// and `Debug` leaves it out.
#[derive(Clone, PartialEq, Eq)]
pub struct FileVersion(Arc<str>);

impl FileVersion {
    #[must_use]
    pub fn new(token: &str) -> Self {
        Self(token.into())
    }

    /// The token, for the backend it came from.
    #[must_use]
    pub fn token(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for FileVersion {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("FileVersion(..)")
    }
}

/// The steps of a backend that act on one version of a file ([`crate::Vfs::versions`]). While
/// another version is there each changes nothing and fails with [`FILE_CHANGED`]; with no file
/// there it is `not_found`.
#[async_trait]
pub trait FileVersions: Send + Sync {
    /// The version of the file now at `path`; `None` when the backend does not know it, and size
    /// and time are all there is.
    async fn version(&self, path: &Path) -> Result<Option<FileVersion>>;

    /// `version` of the file from byte `offset`. The stream ends where that version ends: a file
    /// replaced meanwhile fails it, and is never put together of two. `None` is a file whose
    /// version [`FileVersions::version`] did not know: it is not asked for again, and the file is
    /// told by its size and time.
    async fn open_read_version(
        &self,
        path: &Path,
        offset: u64,
        version: Option<&FileVersion>,
    ) -> Result<ReadStream>;

    /// A file in the place of `version`, as [`crate::Vfs::open_write`] with
    /// [`crate::WriteMode::Truncate`]; `size` where it is known before the first byte. That the
    /// file was replaced may only be known when the stream is shut down.
    async fn open_write_version(
        &self,
        path: &Path,
        version: &FileVersion,
        size: Option<u64>,
    ) -> Result<WriteStream>;

    /// Renames the file `from` onto `to`, where it replaces `version`.
    async fn rename_onto_version(
        &self,
        from: &Path,
        to: &Path,
        version: &FileVersion,
    ) -> Result<()>;

    /// Removes the file `path` while it is `version`.
    async fn remove_version(&self, path: &Path, version: &FileVersion) -> Result<()>;
}

impl VfsError {
    /// Whether another version of the file is there than the one a step was for.
    #[must_use]
    pub fn is_file_changed(&self) -> bool {
        self.code() == FILE_CHANGED
    }
}

#[cfg(test)]
#[path = "versions_tests.rs"]
mod tests;
