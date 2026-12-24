//! A backend whose files are what a real folder also holds and a [`MemoryFs`] has not: links,
//! pipes, files in the cloud, held ones, ones that change while they are read.

use std::{
    io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, SystemTime},
};

use async_trait::async_trait;
use rc_vfs::{Entry, EntryKind, MemoryFs, ReadStream, SeekStream, Vfs, VfsError};

/// What is special about an entry, told by its name.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Oddity {
    Link,
    Pipe,
    CloudOnly,
    Unreadable,
    Gone,
    /// Another program holds it open: Windows refuses to open it (32), elsewhere it is busy.
    Held,
    /// Its time is another one after it was opened.
    Touched,
    /// It holds one byte less than it says.
    Short,
}

/// `ERROR_SHARING_VIOLATION` on Windows, `EBUSY` elsewhere.
const HELD: i32 = if cfg!(windows) { 32 } else { 16 };

/// A [`MemoryFs`] with odd entries; it keeps what was opened and what was listed.
#[derive(Clone)]
pub struct Odd {
    pub fs: MemoryFs,
    odd: Arc<Vec<(&'static str, Oddity)>>,
    opened: Arc<Mutex<Vec<PathBuf>>>,
    listed: Arc<Mutex<Vec<PathBuf>>>,
}

impl Odd {
    pub fn new(odd: &[(&'static str, Oddity)]) -> Self {
        Self {
            fs: MemoryFs::new(),
            odd: Arc::new(odd.to_vec()),
            opened: Arc::default(),
            listed: Arc::default(),
        }
    }

    fn of(&self, name: &str) -> Option<Oddity> {
        let (_, oddity) = self.odd.iter().find(|(odd, _)| *odd == name)?;
        Some(*oddity)
    }

    fn oddity(&self, path: &Path) -> Option<Oddity> {
        self.of(path.file_name()?.to_str()?)
    }

    fn dressed(&self, mut entry: Entry) -> Entry {
        match self.of(&entry.name) {
            Some(Oddity::Link) => {
                entry.kind = EntryKind::Symlink {
                    target: PathBuf::from("/elsewhere"),
                    target_kind: None,
                };
            }
            Some(Oddity::Pipe) => entry.kind = EntryKind::Other,
            Some(Oddity::CloudOnly) => entry.attributes.cloud_only = true,
            _ => {}
        }
        entry
    }

    fn names(paths: &Mutex<Vec<PathBuf>>) -> Vec<String> {
        let paths = paths.lock().expect("paths");
        paths
            .iter()
            .filter_map(|path| Some(path.file_name()?.to_str()?.to_owned()))
            .collect()
    }

    /// The names of the files opened, in order.
    pub fn opened(&self) -> Vec<String> {
        Self::names(&self.opened)
    }

    /// The names of the folders listed, in order.
    pub fn listed(&self) -> Vec<String> {
        Self::names(&self.listed)
    }
}

#[async_trait]
impl rc_vfs::testing::Forward for Odd {
    fn inner(&self) -> &dyn Vfs {
        &self.fs
    }

    async fn list(&self, dir: &Path) -> rc_vfs::Result<Vec<Entry>> {
        self.listed.lock().expect("listed").push(dir.to_owned());
        let entries = Vfs::list(&self.fs, dir).await?;
        Ok(entries
            .into_iter()
            .map(|entry| self.dressed(entry))
            .collect())
    }

    async fn stat(&self, path: &Path) -> rc_vfs::Result<Entry> {
        if self.oddity(path) == Some(Oddity::Gone) {
            return Err(VfsError::NotFound {
                path: path.to_owned(),
            });
        }
        Ok(self.dressed(Vfs::stat(&self.fs, path).await?))
    }

    async fn open_read(&self, path: &Path) -> rc_vfs::Result<ReadStream> {
        self.opened.lock().expect("opened").push(path.to_owned());
        match self.oddity(path) {
            // As a pipe without a writer.
            Some(Oddity::Link | Oddity::Pipe | Oddity::CloudOnly) => {
                std::future::pending::<()>().await;
            }
            Some(Oddity::Unreadable) => {
                return Err(VfsError::PermissionDenied {
                    path: path.to_owned(),
                });
            }
            Some(Oddity::Held) => {
                let refused = io::Error::from_raw_os_error(HELD);
                return Err(VfsError::from_io(refused, path));
            }
            Some(Oddity::Touched) => {
                let later = SystemTime::UNIX_EPOCH + Duration::from_secs(5);
                Vfs::set_mtime(&self.fs, path, later).await?;
            }
            Some(Oddity::Short) => {
                let mut bytes = super::read(&self.fs, &path.to_string_lossy()).await;
                bytes.pop();
                return Ok(Box::new(io::Cursor::new(bytes)));
            }
            Some(Oddity::Gone) | None => {}
        }
        Vfs::open_read(&self.fs, path).await
    }

    async fn open_read_seekable(&self, path: &Path) -> rc_vfs::Result<SeekStream> {
        self.opened.lock().expect("opened").push(path.to_owned());
        Vfs::open_read_seekable(&self.fs, path).await
    }
}
