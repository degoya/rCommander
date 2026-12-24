//! Object storage behind a connection that breaks (RC-130-72): a tree whose files appear whole or not
//! at all, and which fails as the engine's adapter does (`NotConnected`) - in the middle of a file,
//! as it is handed over, or once it is there and only the answer is missing. Meanwhile another
//! program may take the name.

use std::{
    collections::{HashMap, VecDeque},
    io,
    path::{Path, PathBuf},
    pin::Pin,
    sync::{Arc, Mutex, MutexGuard},
    task::{Context, Poll},
};

use async_trait::async_trait;
use rc_ops::Backend;
use rc_vfs::{
    BackendId, FILE_CHANGED, FileVersion, FileVersions, MemoryFs, ReadStream, TreeFeatures, Vfs,
    VfsError, VfsPath, WriteMode, WriteStream,
};
use tokio::io::{AsyncWrite, AsyncWriteExt as _};

use super::{Harness, jobs_on_tree};

/// Bytes of a file that go through before [`Fault::Midway`].
const MIDWAY: usize = 8 * 1024;

/// How one write ends; each is used up by the next write it fits.
#[derive(Debug, Clone)]
pub enum Fault {
    /// The connection breaks in the middle of the file.
    Midway,
    /// It breaks as the whole file is handed over, and nothing of it arrives; the bytes are what
    /// another program puts there before it is back.
    Lost(Option<Vec<u8>>),
    /// The file is there, the answer is lost; the bytes as for [`Fault::Lost`].
    Answer(Option<Vec<u8>>),
    /// The server refuses the file at its end.
    Refused(io::ErrorKind),
}

#[derive(Default)]
struct State {
    faults: VecDeque<Fault>,
    written: HashMap<PathBuf, u64>,
    /// Every write that was opened.
    writes: Vec<(PathBuf, WriteMode)>,
    /// Looks and versions asked for that find the connection still gone, from the next fault on
    /// and now.
    then_gone: u32,
    gone: u32,
}

/// The files of the tree and what happens to its connection.
#[derive(Clone, Default)]
pub struct Drive {
    pub fs: MemoryFs,
    state: Arc<Mutex<State>>,
}

pub fn lost() -> io::Error {
    io::Error::new(io::ErrorKind::NotConnected, "plugin_http_failed")
}

impl Drive {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().expect("state")
    }

    pub fn fail(&self, faults: impl IntoIterator<Item = Fault>) {
        self.state().faults.extend(faults);
    }

    /// The first `calls` looks at a file after the next fault still find the connection gone.
    pub fn stay_away(&self, calls: u32) {
        self.state().then_gone = calls;
    }

    /// How the write that ends now ends.
    fn next_fault(&self) -> Option<Fault> {
        let mut state = self.state();
        let fault = state.faults.pop_front()?;
        state.gone = std::mem::take(&mut state.then_gone);
        Some(fault)
    }

    /// Whether every fault happened.
    pub fn all_happened(&self) -> bool {
        let state = self.state();
        state.faults.is_empty() && state.then_gone == 0 && state.gone == 0
    }

    pub fn writes(&self) -> usize {
        self.state().writes.len()
    }

    fn reach(&self, path: &Path) -> rc_vfs::Result<()> {
        let mut state = self.state();
        if state.gone == 0 {
            return Ok(());
        }
        state.gone -= 1;
        Err(VfsError::from_io(lost(), path))
    }

    pub async fn put(&self, path: &Path, bytes: &[u8]) -> io::Result<()> {
        let opened = Vfs::open_write(&self.fs, path, WriteMode::Truncate).await;
        let mut file = opened.map_err(VfsError::into_io)?;
        file.write_all(bytes).await?;
        file.shutdown().await?;
        *self.state().written.entry(path.to_path_buf()).or_default() += 1;
        Ok(())
    }

    fn version_of(&self, path: &Path) -> FileVersion {
        let written = self.state().written.get(path).copied().unwrap_or(0);
        FileVersion::new(&written.to_string())
    }

    async fn check(&self, path: &Path, onto: &Onto) -> rc_vfs::Result<()> {
        match (Vfs::stat(&self.fs, path).await, onto) {
            (Ok(_), Onto::Free) => Err(VfsError::AlreadyExists {
                path: path.to_path_buf(),
            }),
            (Ok(_), Onto::Version(version)) if self.version_of(path) != *version => {
                Err(VfsError::Plugin {
                    path: path.to_path_buf(),
                    code: FILE_CHANGED,
                    said: None,
                })
            }
            (Err(error), Onto::Version(_)) => Err(error),
            _ => Ok(()),
        }
    }

    fn open(&self, path: &Path, mode: WriteMode, onto: Onto) -> WriteStream {
        self.state().writes.push((path.to_path_buf(), mode));
        Box::new(Whole {
            drive: self.clone(),
            path: path.to_path_buf(),
            onto,
            bytes: Vec::new(),
            ending: None,
        })
    }
}

/// What a file is written onto.
#[derive(Clone)]
enum Onto {
    Free,
    Anything,
    Version(FileVersion),
}

struct Tree {
    drive: Drive,
    /// Whether the plugin knows the version of a file.
    versions: bool,
}

pub fn drive_id() -> BackendId {
    BackendId::Plugin {
        plugin: "lossy-drive".to_owned(),
        connection_id: None,
    }
}

pub fn on_drive(path: &str) -> VfsPath {
    VfsPath {
        backend: drive_id(),
        path: PathBuf::from(path),
    }
}

/// The drive registered with the queue, with `versions` or with size and time alone.
pub fn drive(harness: &Harness, versions: bool) -> Drive {
    let drive = Drive::default();
    let tree = Tree {
        drive: drive.clone(),
        versions,
    };
    let backend = Backend::new(Arc::new(tree));
    harness.queue.register(drive_id(), backend);
    drive
}

#[async_trait]
impl rc_vfs::testing::Forward for Tree {
    fn inner(&self) -> &dyn Vfs {
        &self.drive.fs
    }
    fn tree_features(&self) -> Option<TreeFeatures> {
        Some(jobs_on_tree::whole())
    }
    fn versions(&self) -> Option<&dyn FileVersions> {
        self.versions.then_some(self as &dyn FileVersions)
    }
    async fn stat(&self, path: &Path) -> rc_vfs::Result<rc_vfs::Entry> {
        self.drive.reach(path)?;
        Vfs::stat(&self.drive.fs, path).await
    }
    async fn open_write(&self, path: &Path, mode: WriteMode) -> rc_vfs::Result<WriteStream> {
        let onto = match mode {
            WriteMode::CreateNew => Onto::Free,
            WriteMode::Truncate | WriteMode::Append => Onto::Anything,
        };
        self.drive.reach(path)?;
        self.drive.check(path, &onto).await?;
        Ok(self.drive.open(path, mode, onto))
    }
}

#[async_trait]
impl FileVersions for Tree {
    async fn version(&self, path: &Path) -> rc_vfs::Result<Option<FileVersion>> {
        self.drive.reach(path)?;
        Vfs::stat(&self.drive.fs, path).await?;
        Ok(Some(self.drive.version_of(path)))
    }
    async fn open_read_version(
        &self,
        path: &Path,
        offset: u64,
        version: Option<&FileVersion>,
    ) -> rc_vfs::Result<ReadStream> {
        if let Some(version) = version {
            let version = Onto::Version(version.clone());
            self.drive.check(path, &version).await?;
        }
        Vfs::open_read_at(&self.drive.fs, path, offset).await
    }
    async fn open_write_version(
        &self,
        path: &Path,
        version: &FileVersion,
        _size: Option<u64>,
    ) -> rc_vfs::Result<WriteStream> {
        self.drive.reach(path)?;
        let onto = Onto::Version(version.clone());
        Ok(self.drive.open(path, WriteMode::Truncate, onto))
    }
    async fn rename_onto_version(
        &self,
        from: &Path,
        _to: &Path,
        _version: &FileVersion,
    ) -> rc_vfs::Result<()> {
        Err(VfsError::Unsupported {
            path: from.to_path_buf(),
            operation: "renaming",
        })
    }
    async fn remove_version(&self, path: &Path, version: &FileVersion) -> rc_vfs::Result<()> {
        let version = Onto::Version(version.clone());
        self.drive.check(path, &version).await?;
        Vfs::remove_file(&self.drive.fs, path).await
    }
}

type Ending = Pin<Box<dyn Future<Output = io::Result<()>> + Send>>;

/// A write that shows nothing until it is shut down.
struct Whole {
    drive: Drive,
    path: PathBuf,
    onto: Onto,
    bytes: Vec<u8>,
    ending: Option<Ending>,
}

impl AsyncWrite for Whole {
    fn poll_write(
        mut self: Pin<&mut Self>,
        _: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<io::Result<usize>> {
        if self.bytes.len() >= MIDWAY {
            let mut state = self.drive.state();
            if matches!(state.faults.front(), Some(Fault::Midway)) {
                state.faults.pop_front();
                return Poll::Ready(Err(lost()));
            }
        }
        self.bytes.extend_from_slice(bytes);
        Poll::Ready(Ok(bytes.len()))
    }

    fn poll_flush(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }

    fn poll_shutdown(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        let ending = this.ending.get_or_insert_with(|| {
            let (drive, path, onto) = (this.drive.clone(), this.path.clone(), this.onto.clone());
            let bytes = std::mem::take(&mut this.bytes);
            Box::pin(async move {
                let fault = drive.next_fault();
                match &fault {
                    Some(Fault::Refused(kind)) => return Err(io::Error::from(*kind)),
                    Some(Fault::Midway | Fault::Lost(None)) => return Err(lost()),
                    Some(Fault::Lost(Some(theirs))) => {
                        drive.put(&path, theirs).await?;
                        return Err(lost());
                    }
                    Some(Fault::Answer(_)) | None => {}
                }
                let free = drive.check(&path, &onto).await;
                free.map_err(VfsError::into_io)?;
                drive.put(&path, &bytes).await?;
                match fault {
                    Some(Fault::Answer(theirs)) => {
                        if let Some(theirs) = theirs {
                            drive.put(&path, &theirs).await?;
                        }
                        Err(lost())
                    }
                    _ => Ok(()),
                }
            })
        });
        ending.as_mut().poll(context)
    }
}
