//! One file held in memory as a file system: what was read for the scanner is looked into for
//! encrypted entries without reading - or loading - it a second time.

use std::{
    io,
    path::{Path, PathBuf},
    sync::Arc,
    time::SystemTime,
};

use async_trait::async_trait;
use rc_vfs::{
    Capabilities, Entry, EntryKind, ReadStream, Result, SeekStream, SetAttributes, Vfs, VfsError,
    WriteMode, WriteStream,
};

/// The bytes behind a reader, shared with whoever else holds them.
struct Shared(Arc<Vec<u8>>);

impl AsRef<[u8]> for Shared {
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}

/// The file `path` with `bytes` in it, read-only; nothing else is there.
pub(super) struct OneFile {
    path: PathBuf,
    bytes: Arc<Vec<u8>>,
}

impl OneFile {
    pub(super) fn new(path: &Path, bytes: Arc<Vec<u8>>) -> Self {
        Self {
            path: path.to_path_buf(),
            bytes,
        }
    }

    fn reader(&self, path: &Path) -> Result<io::Cursor<Shared>> {
        if path == self.path {
            Ok(io::Cursor::new(Shared(Arc::clone(&self.bytes))))
        } else {
            Err(VfsError::NotFound {
                path: path.to_path_buf(),
            })
        }
    }
}

fn read_only(path: &Path) -> VfsError {
    VfsError::Unsupported {
        path: path.to_path_buf(),
        operation: "changing a file held in memory",
    }
}

#[async_trait]
impl Vfs for OneFile {
    fn capabilities(&self) -> Capabilities {
        Capabilities {
            rename_across_dirs: false,
            symlinks: false,
            case_sensitive: true,
            unix_mode: false,
            set_mtime: false,
            free_space: false,
        }
    }

    async fn list(&self, dir: &Path) -> Result<Vec<Entry>> {
        Err(VfsError::NotFound {
            path: dir.to_path_buf(),
        })
    }

    async fn stat(&self, path: &Path) -> Result<Entry> {
        let size = self.reader(path)?.get_ref().0.len() as u64;
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        Ok(Entry {
            size,
            ..Entry::new(name, EntryKind::File)
        })
    }

    async fn open_read(&self, path: &Path) -> Result<ReadStream> {
        Ok(Box::new(self.reader(path)?))
    }

    async fn open_read_at(&self, path: &Path, offset: u64) -> Result<ReadStream> {
        let mut reader = self.reader(path)?;
        reader.set_position(offset);
        Ok(Box::new(reader))
    }

    async fn open_read_seekable(&self, path: &Path) -> Result<SeekStream> {
        Ok(Box::new(self.reader(path)?))
    }

    async fn open_write(&self, path: &Path, _mode: WriteMode) -> Result<WriteStream> {
        Err(read_only(path))
    }

    async fn mkdir(&self, path: &Path, _recursive: bool) -> Result<()> {
        Err(read_only(path))
    }

    async fn rename(&self, from: &Path, _to: &Path) -> Result<()> {
        Err(read_only(from))
    }

    async fn remove_file(&self, path: &Path) -> Result<()> {
        Err(read_only(path))
    }

    async fn remove_dir(&self, path: &Path, _recursive: bool) -> Result<()> {
        Err(read_only(path))
    }

    async fn set_mtime(&self, path: &Path, _modified: SystemTime) -> Result<()> {
        Err(read_only(path))
    }

    async fn set_attributes(&self, path: &Path, _change: SetAttributes) -> Result<()> {
        Err(read_only(path))
    }
}
