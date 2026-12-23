//! [`Store`] as the plugin host has it: a session of the plugin's tree.

use std::sync::Arc;

use async_trait::async_trait;
use rc_plugin_api::filesystem::{Entry, Listing, WriteMode};
use rc_plugin_host::{Asker, FilesystemSession, SinkWriter, SourceReader};

use super::store::{Answer, Store};

// By path everywhere: the session's methods have the trait's names.
#[async_trait]
impl Store for FilesystemSession {
    fn is_closed(&self) -> bool {
        FilesystemSession::is_closed(self)
    }

    async fn list(
        &mut self,
        asker: &Arc<dyn Asker>,
        path: &str,
        cursor: Option<&str>,
    ) -> Answer<Listing> {
        FilesystemSession::list(self, asker, path, cursor).await
    }

    async fn stat(&mut self, asker: &Arc<dyn Asker>, path: &str) -> Answer<Entry> {
        FilesystemSession::stat(self, asker, path).await
    }

    async fn read(
        &mut self,
        asker: &Arc<dyn Asker>,
        path: &str,
        offset: u64,
        length: u64,
        out: Box<dyn SinkWriter>,
    ) -> Answer<u64> {
        FilesystemSession::read(self, asker, path, offset, Some(length), out).await
    }

    async fn write(
        &mut self,
        asker: &Arc<dyn Asker>,
        path: &str,
        mode: WriteMode,
        src: Arc<dyn SourceReader>,
    ) -> Answer<()> {
        FilesystemSession::write(self, asker, path, mode, src).await
    }

    async fn rename(
        &mut self,
        asker: &Arc<dyn Asker>,
        old: &str,
        new: &str,
        replace: bool,
    ) -> Answer<()> {
        FilesystemSession::rename(self, asker, old, new, replace).await
    }

    async fn mkdir(&mut self, asker: &Arc<dyn Asker>, path: &str) -> Answer<()> {
        FilesystemSession::mkdir(self, asker, path).await
    }

    async fn remove_file(&mut self, asker: &Arc<dyn Asker>, path: &str) -> Answer<()> {
        FilesystemSession::remove_file(self, asker, path).await
    }

    async fn remove_dir(&mut self, asker: &Arc<dyn Asker>, path: &str) -> Answer<()> {
        FilesystemSession::remove_dir(self, asker, path).await
    }

    async fn set_mtime(
        &mut self,
        asker: &Arc<dyn Asker>,
        path: &str,
        modified: &str,
    ) -> Answer<()> {
        FilesystemSession::set_mtime(self, asker, path, modified).await
    }

    async fn set_attributes(
        &mut self,
        asker: &Arc<dyn Asker>,
        path: &str,
        attributes: u32,
    ) -> Answer<()> {
        FilesystemSession::set_attributes(self, asker, path, attributes).await
    }

    async fn free_space(&mut self, asker: &Arc<dyn Asker>, path: &str) -> Answer<Option<u64>> {
        FilesystemSession::free_space(self, asker, path).await
    }

    async fn stat_version(&mut self, asker: &Arc<dyn Asker>, path: &str) -> Answer<Option<String>> {
        FilesystemSession::stat_version(self, asker, path).await
    }

    async fn read_version(
        &mut self,
        asker: &Arc<dyn Asker>,
        path: &str,
        version: &str,
        (offset, length): (u64, u64),
        out: Box<dyn SinkWriter>,
    ) -> Answer<u64> {
        FilesystemSession::read_version(self, asker, path, version, offset, length, out).await
    }

    async fn write_version(
        &mut self,
        asker: &Arc<dyn Asker>,
        path: &str,
        version: &str,
        src: Arc<dyn SourceReader>,
    ) -> Answer<()> {
        FilesystemSession::write_version(self, asker, path, version, src).await
    }

    async fn rename_version(
        &mut self,
        asker: &Arc<dyn Asker>,
        old: &str,
        new: &str,
        version: &str,
    ) -> Answer<()> {
        FilesystemSession::rename_version(self, asker, old, new, version).await
    }

    async fn remove_version(
        &mut self,
        asker: &Arc<dyn Asker>,
        path: &str,
        version: &str,
    ) -> Answer<()> {
        FilesystemSession::remove_version(self, asker, path, version).await
    }
}
