//! A file system whose files are read, and where it is said so written, under the speed limit.
//! Everything else goes to the file system below as it is - a server's copy of its own files too
//! ([`Vfs::copy_file`], RC-130-87): their contents do not cross the line the limit is for.

use std::{path::Path, sync::Arc, time::SystemTime};

use async_trait::async_trait;
use rc_vfs::{
    Capabilities, CopyWatch, Details, Entry, FileVersion, FileVersions, LinkKind, Listed,
    PropertyCapabilities, PropertyChange, ReadStream, Result, SeekStream, SetAttributes, Settled,
    TreeFeatures, Vfs, VfsError, WriteMode, WriteStream,
};
use tokio::sync::mpsc::Sender;

use super::{SpeedLimit, stream::Limited};
use crate::control::Control;

pub(super) struct LimitedFs {
    inner: Arc<dyn Vfs>,
    speed: Arc<SpeedLimit>,
    control: Control,
    /// What is written counts too.
    written: bool,
}

impl LimitedFs {
    pub(super) fn new(
        inner: Arc<dyn Vfs>,
        speed: Arc<SpeedLimit>,
        control: Control,
        written: bool,
    ) -> Self {
        Self {
            inner,
            speed,
            control,
            written,
        }
    }

    fn stream<S>(&self, inner: S) -> Limited<S> {
        Limited::new(inner, Arc::clone(&self.speed), self.control.clone())
    }

    fn reading(&self, stream: ReadStream) -> ReadStream {
        Box::new(self.stream(stream))
    }

    fn writing(&self, stream: WriteStream) -> WriteStream {
        if self.written {
            Box::new(self.stream(stream))
        } else {
            stream
        }
    }

    /// The versions below, which [`Vfs::versions`] answered for before anyone asks here.
    fn versioned(&self, path: &Path) -> Result<&dyn FileVersions> {
        self.inner.versions().ok_or_else(|| VfsError::Unsupported {
            path: path.to_path_buf(),
            operation: "telling versions of a file apart",
        })
    }
}

#[async_trait]
impl Vfs for LimitedFs {
    fn capabilities(&self) -> Capabilities {
        self.inner.capabilities()
    }

    fn tree_features(&self) -> Option<TreeFeatures> {
        self.inner.tree_features()
    }

    fn versions(&self) -> Option<&dyn FileVersions> {
        self.inner.versions().map(|_| self as &dyn FileVersions)
    }

    fn attended(&self) -> Option<Arc<dyn Vfs>> {
        let attended = self.inner.attended()?;
        Some(Arc::new(Self::new(
            attended,
            Arc::clone(&self.speed),
            self.control.clone(),
            self.written,
        )))
    }

    async fn list(&self, dir: &Path) -> Result<Vec<Entry>> {
        self.inner.list(dir).await
    }

    async fn list_counted(&self, dir: &Path) -> Result<Listed> {
        self.inner.list_counted(dir).await
    }

    async fn list_batches(&self, dir: &Path, batches: Sender<Vec<Entry>>) -> Result<()> {
        self.inner.list_batches(dir, batches).await
    }

    async fn stat(&self, path: &Path) -> Result<Entry> {
        self.inner.stat(path).await
    }

    async fn open_read(&self, path: &Path) -> Result<ReadStream> {
        Ok(self.reading(self.inner.open_read(path).await?))
    }

    async fn open_read_at(&self, path: &Path, offset: u64) -> Result<ReadStream> {
        Ok(self.reading(self.inner.open_read_at(path, offset).await?))
    }

    async fn open_read_seekable(&self, path: &Path) -> Result<SeekStream> {
        let stream = self.inner.open_read_seekable(path).await?;
        Ok(Box::new(self.stream(stream)))
    }

    async fn open_write(&self, path: &Path, mode: WriteMode) -> Result<WriteStream> {
        Ok(self.writing(self.inner.open_write(path, mode).await?))
    }

    async fn open_write_sized(
        &self,
        path: &Path,
        mode: WriteMode,
        size: u64,
    ) -> Result<WriteStream> {
        let stream = self.inner.open_write_sized(path, mode, size).await?;
        Ok(self.writing(stream))
    }

    async fn copy_file(&self, from: &Path, to: &Path, watch: Arc<CopyWatch>) -> Result<u64> {
        self.inner.copy_file(from, to, watch).await
    }

    async fn mkdir(&self, path: &Path, recursive: bool) -> Result<()> {
        self.inner.mkdir(path, recursive).await
    }

    async fn rename(&self, from: &Path, to: &Path) -> Result<()> {
        self.inner.rename(from, to).await
    }

    async fn rename_no_replace(&self, from: &Path, to: &Path) -> Result<()> {
        self.inner.rename_no_replace(from, to).await
    }

    fn settles_new_files(&self) -> bool {
        self.inner.settles_new_files()
    }

    async fn open_settled(&self, path: &Path, settled: Settled<'_>) -> Result<WriteStream> {
        Ok(self.writing(self.inner.open_settled(path, settled).await?))
    }

    async fn rename_replacing(&self, from: &Path, to: &Path) -> Result<()> {
        self.inner.rename_replacing(from, to).await
    }

    async fn remove_file(&self, path: &Path) -> Result<()> {
        self.inner.remove_file(path).await
    }

    async fn remove_dir(&self, path: &Path, recursive: bool) -> Result<()> {
        self.inner.remove_dir(path, recursive).await
    }

    async fn set_mtime(&self, path: &Path, modified: SystemTime) -> Result<()> {
        self.inner.set_mtime(path, modified).await
    }

    async fn set_attributes(&self, path: &Path, change: SetAttributes) -> Result<()> {
        self.inner.set_attributes(path, change).await
    }

    async fn set_mtime_and_attributes(
        &self,
        path: &Path,
        modified: Option<SystemTime>,
        change: SetAttributes,
    ) -> Result<()> {
        self.inner
            .set_mtime_and_attributes(path, modified, change)
            .await
    }

    async fn sync(&self, path: &Path) -> Result<()> {
        self.inner.sync(path).await
    }

    async fn free_space(&self, path: &Path) -> Result<Option<u64>> {
        self.inner.free_space(path).await
    }

    fn property_capabilities(&self) -> PropertyCapabilities {
        self.inner.property_capabilities()
    }

    async fn details(&self, path: &Path) -> Result<Details> {
        self.inner.details(path).await
    }

    async fn list_details(&self, dir: &Path) -> Result<Vec<(Entry, Details)>> {
        self.inner.list_details(dir).await
    }

    async fn set_properties(&self, path: &Path, change: PropertyChange) -> Result<()> {
        self.inner.set_properties(path, change).await
    }

    async fn create_link(&self, link: &Path, target: &Path, kind: LinkKind) -> Result<()> {
        self.inner.create_link(link, target, kind).await
    }
}

#[async_trait]
impl FileVersions for LimitedFs {
    async fn version(&self, path: &Path) -> Result<Option<FileVersion>> {
        self.versioned(path)?.version(path).await
    }

    async fn open_read_version(
        &self,
        path: &Path,
        offset: u64,
        version: Option<&FileVersion>,
    ) -> Result<ReadStream> {
        let versions = self.versioned(path)?;
        let stream = versions.open_read_version(path, offset, version).await?;
        Ok(self.reading(stream))
    }

    async fn open_write_version(
        &self,
        path: &Path,
        version: &FileVersion,
        size: Option<u64>,
    ) -> Result<WriteStream> {
        let versions = self.versioned(path)?;
        let stream = versions.open_write_version(path, version, size).await?;
        Ok(self.writing(stream))
    }

    async fn rename_onto_version(
        &self,
        from: &Path,
        to: &Path,
        version: &FileVersion,
    ) -> Result<()> {
        let versions = self.versioned(to)?;
        versions.rename_onto_version(from, to, version).await
    }

    async fn remove_version(&self, path: &Path, version: &FileVersion) -> Result<()> {
        self.versioned(path)?.remove_version(path, version).await
    }
}

#[cfg(test)]
#[path = "vfs_tests.rs"]
mod tests;
