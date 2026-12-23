//! A tree that tells the versions of its files apart, as object storage does (RC-130-13), and lets
//! another program at them as a step begins.

use std::{
    collections::{HashMap, VecDeque},
    io,
    path::{Path, PathBuf},
    pin::Pin,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    task::{Context, Poll},
};

use async_trait::async_trait;
use rc_vfs::{
    Capabilities, Entry, FILE_CHANGED, FileVersion, FileVersions, MemoryFs, ReadStream,
    TreeFeatures, Vfs, VfsError, WriteMode, WriteStream,
};
use tokio::io::{AsyncRead, AsyncReadExt as _, AsyncWrite, AsyncWriteExt as _, ReadBuf};

/// What another program does to a file as the call named begins; `None` removes it.
type Meanwhile = (&'static str, PathBuf, Option<Vec<u8>>);

/// The files of a tree with the version of each.
#[derive(Clone, Default)]
pub struct Files {
    pub fs: MemoryFs,
    written: Arc<Mutex<HashMap<PathBuf, u64>>>,
    meanwhile: Arc<Mutex<VecDeque<Meanwhile>>>,
    calls: Arc<Mutex<Vec<String>>>,
    /// The plugin says of every file's version that there is no such file.
    pub denies: Arc<AtomicBool>,
}

fn changed(path: &Path) -> VfsError {
    VfsError::Plugin {
        path: path.to_path_buf(),
        code: FILE_CHANGED,
        said: None,
    }
}

impl Files {
    fn bump(&self, path: &Path) {
        let mut written = self.written.lock().expect("written");
        *written.entry(path.to_path_buf()).or_default() += 1;
    }

    fn now(&self, path: &Path) -> FileVersion {
        let written = self.written.lock().expect("written");
        FileVersion::new(&written.get(path).copied().unwrap_or(0).to_string())
    }

    fn check(&self, path: &Path, version: &FileVersion) -> rc_vfs::Result<()> {
        if self.now(path) == *version {
            Ok(())
        } else {
            Err(changed(path))
        }
    }

    /// Another program writes `bytes` to `path` as `call` begins, or removes the file. `landed` is the
    /// first look at a file that is there, `half` the middle of a reading, where the file is only
    /// touched, and `lost` the same place, where the connection breaks.
    pub fn meanwhile(&self, call: &'static str, path: &str, bytes: Option<Vec<u8>>) {
        let what = (call, PathBuf::from(path), bytes);
        self.meanwhile.lock().expect("meanwhile").push_back(what);
    }

    async fn begin(&self, call: &str) {
        self.calls.lock().expect("calls").push(call.to_owned());
        loop {
            let next = {
                let mut meanwhile = self.meanwhile.lock().expect("meanwhile");
                match meanwhile.front() {
                    Some((starts, ..)) if *starts == call => meanwhile.pop_front(),
                    _ => None,
                }
            };
            let Some((_, path, bytes)) = next else { return };
            match bytes {
                Some(bytes) => put(&self.fs, &path, &bytes).await.expect("put"),
                None => Vfs::remove_file(&self.fs, &path).await.expect("remove"),
            }
            self.bump(&path);
        }
    }

    /// Whether everything planned happened.
    pub fn all_happened(&self) -> bool {
        self.meanwhile.lock().expect("meanwhile").is_empty()
    }

    pub fn called(&self, call: &str) -> usize {
        let calls = self.calls.lock().expect("calls");
        calls.iter().filter(|made| *made == call).count()
    }
}

async fn put(fs: &MemoryFs, path: &Path, bytes: &[u8]) -> io::Result<()> {
    let opened = Vfs::open_write(fs, path, WriteMode::Truncate).await;
    let mut file = opened.map_err(VfsError::into_io)?;
    file.write_all(bytes).await?;
    file.shutdown().await
}

pub struct Tree {
    pub files: Files,
    pub features: TreeFeatures,
}

#[async_trait]
impl rc_vfs::testing::Forward for Tree {
    fn inner(&self) -> &dyn Vfs {
        &self.files.fs
    }
    fn capabilities(&self) -> Capabilities {
        Capabilities {
            rename_across_dirs: self.features.rename,
            ..Vfs::capabilities(&self.files.fs)
        }
    }
    fn tree_features(&self) -> Option<TreeFeatures> {
        Some(self.features)
    }
    fn versions(&self) -> Option<&dyn FileVersions> {
        Some(self)
    }
    async fn stat(&self, path: &Path) -> rc_vfs::Result<Entry> {
        let there = Vfs::stat(&self.files.fs, path).await?;
        if there.is_dir_like() {
            return Ok(there);
        }
        self.files.begin("landed").await;
        Vfs::stat(&self.files.fs, path).await
    }
    async fn open_read(&self, path: &Path) -> rc_vfs::Result<ReadStream> {
        self.files.begin("read").await;
        Vfs::open_read(&self.files.fs, path).await
    }
    async fn open_write(&self, path: &Path, mode: WriteMode) -> rc_vfs::Result<WriteStream> {
        self.files.begin("write").await;
        self.files.bump(path);
        Vfs::open_write(&self.files.fs, path, mode).await
    }
    async fn open_write_sized(
        &self,
        path: &Path,
        mode: WriteMode,
        _size: u64,
    ) -> rc_vfs::Result<WriteStream> {
        rc_vfs::testing::Forward::open_write(self, path, mode).await
    }
    async fn remove_file(&self, path: &Path) -> rc_vfs::Result<()> {
        self.files.begin("remove").await;
        Vfs::remove_file(&self.files.fs, path).await
    }
}

#[async_trait]
impl FileVersions for Tree {
    async fn version(&self, path: &Path) -> rc_vfs::Result<Option<FileVersion>> {
        self.files.begin("version").await;
        if self.files.denies.load(Ordering::SeqCst) {
            return Err(VfsError::NotFound {
                path: path.to_path_buf(),
            });
        }
        Vfs::stat(&self.files.fs, path).await?;
        Ok(Some(self.files.now(path)))
    }
    async fn open_read_version(
        &self,
        path: &Path,
        offset: u64,
        version: Option<&FileVersion>,
    ) -> rc_vfs::Result<ReadStream> {
        let version = version.expect("every file here has one");
        self.files.begin("read_version").await;
        self.files.check(path, version)?;
        let mut stream = Vfs::open_read(&self.files.fs, path).await?;
        let mut bytes = Vec::new();
        let read = stream.read_to_end(&mut bytes).await;
        read.map_err(|error| VfsError::from_io(error, path))?;
        let from = usize::try_from(offset).expect("small").min(bytes.len());
        Ok(Box::new(Pinned {
            files: self.files.clone(),
            path: path.to_path_buf(),
            version: version.clone(),
            bytes: bytes.split_off(from),
            at: 0,
        }))
    }
    async fn open_write_version(
        &self,
        path: &Path,
        version: &FileVersion,
        _size: Option<u64>,
    ) -> rc_vfs::Result<WriteStream> {
        Ok(Box::new(Whole {
            files: self.files.clone(),
            path: path.to_path_buf(),
            version: version.clone(),
            bytes: Vec::new(),
            ending: None,
        }))
    }
    async fn rename_onto_version(
        &self,
        from: &Path,
        to: &Path,
        version: &FileVersion,
    ) -> rc_vfs::Result<()> {
        self.files.begin("rename_version").await;
        Vfs::stat(&self.files.fs, to).await?;
        self.files.check(to, version)?;
        self.files.bump(to);
        Vfs::rename_replacing(&self.files.fs, from, to).await
    }
    async fn remove_version(&self, path: &Path, version: &FileVersion) -> rc_vfs::Result<()> {
        self.files.begin("remove_version").await;
        self.files.check(path, version)?;
        Vfs::remove_file(&self.files.fs, path).await
    }
}

/// One version, which ends with an error once another one is there.
struct Pinned {
    files: Files,
    path: PathBuf,
    version: FileVersion,
    bytes: Vec<u8>,
    at: usize,
}

impl AsyncRead for Pinned {
    fn poll_read(
        mut self: Pin<&mut Self>,
        _: &mut Context<'_>,
        out: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        if self.at >= self.bytes.len() / 2 {
            // What another program does in the middle of the file.
            let mut meanwhile = self.files.meanwhile.lock().expect("meanwhile");
            match meanwhile.front() {
                Some(("half", ..)) => {
                    meanwhile.pop_front();
                    self.files.bump(&self.path);
                }
                Some(("lost", ..)) if self.at > 0 => {
                    meanwhile.pop_front();
                    return Poll::Ready(Err(io::ErrorKind::ConnectionReset.into()));
                }
                _ => {}
            }
        }
        if let Err(error) = self.files.check(&self.path, &self.version) {
            return Poll::Ready(Err(error.into_io()));
        }
        let end = self.bytes.len().min(self.at + out.remaining().min(4096));
        out.put_slice(&self.bytes[self.at..end]);
        self.at = end;
        Poll::Ready(Ok(()))
    }
}

type Ending = Pin<Box<dyn Future<Output = io::Result<()>> + Send>>;

/// A write that shows nothing until it is shut down, and then only over its version.
struct Whole {
    files: Files,
    path: PathBuf,
    version: FileVersion,
    bytes: Vec<u8>,
    ending: Option<Ending>,
}

impl AsyncWrite for Whole {
    fn poll_write(
        mut self: Pin<&mut Self>,
        _: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<io::Result<usize>> {
        self.bytes.extend_from_slice(bytes);
        Poll::Ready(Ok(bytes.len()))
    }

    fn poll_flush(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        let ending = this.ending.get_or_insert_with(|| {
            let (files, path) = (this.files.clone(), this.path.clone());
            let (version, bytes) = (this.version.clone(), std::mem::take(&mut this.bytes));
            Box::pin(async move {
                files.begin("write_version").await;
                let there = Vfs::stat(&files.fs, &path).await;
                there.map_err(VfsError::into_io)?;
                files.check(&path, &version).map_err(VfsError::into_io)?;
                files.bump(&path);
                put(&files.fs, &path, &bytes).await
            })
        });
        ending.as_mut().poll(cx)
    }
}
