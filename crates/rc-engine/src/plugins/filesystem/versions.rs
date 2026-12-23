//! The steps of a plugin's tree that act on one version of a file ([`rc_vfs::FileVersions`],
//! RC-130-13), for a plugin that tells versions apart (contract 0.10.0). Any other answers
//! `version` with `None`, and nothing here is called again.

use std::path::Path;

use async_trait::async_trait;
use rc_vfs::{FileVersion, FileVersions, ReadStream, Result, WriteStream};

use super::{
    errors::{of_version, tree_error, wire_path},
    pool::Urgency,
    read::{Version, ends_at},
    vfs::TreeVfs,
    write::Onto,
};

impl TreeVfs {
    /// The version of `path`, held to be `size` bytes long: what a reading that seeks from the
    /// file's end needs. `None` where the plugin does not know versions.
    pub(super) async fn version_of_size(
        &self,
        path: &Path,
        size: u64,
    ) -> Result<Option<FileVersion>> {
        let wire = wire_path(path)?;
        self.call(Urgency::Transfer, move |store, asker| {
            Box::pin(async move {
                let Some(token) = store.stat_version(asker, &wire).await? else {
                    return Ok(None);
                };
                let version = FileVersion::new(&token);
                ends_at(store, asker, &wire, &version, size).await?;
                Ok(Some(version))
            })
        })
        .await
        .map_err(|refusal| tree_error(&refusal, path))
    }
}

#[async_trait]
impl FileVersions for TreeVfs {
    async fn version(&self, path: &Path) -> Result<Option<FileVersion>> {
        let wire = wire_path(path)?;
        let token = self.call(Urgency::Short, move |store, asker| {
            Box::pin(async move { store.stat_version(asker, &wire).await })
        });
        let token = token.await.map_err(|refusal| tree_error(&refusal, path))?;
        Ok(token.as_deref().map(FileVersion::new))
    }

    async fn open_read_version(
        &self,
        path: &Path,
        offset: u64,
        version: Option<&FileVersion>,
    ) -> Result<ReadStream> {
        let version = version.map_or(Version::Unknown, |known| Version::Known(known.clone()));
        self.open_from(path, offset, Some(version)).await
    }

    async fn open_write_version(
        &self,
        path: &Path,
        version: &FileVersion,
        size: Option<u64>,
    ) -> Result<WriteStream> {
        self.needs(self.tree.features.write, path, "writing files")?;
        self.write_onto(path, Onto::Version(version.clone()), size)
            .await
    }

    async fn rename_onto_version(
        &self,
        from: &Path,
        to: &Path,
        version: &FileVersion,
    ) -> Result<()> {
        self.needs(self.tree.features.rename, from, "renaming")?;
        let (old, new) = (wire_path(from)?, wire_path(to)?);
        if old == new {
            return Ok(());
        }
        let version = version.clone();
        let renamed = self.call(Urgency::Short, move |store, asker| {
            Box::pin(async move {
                let renamed = store.rename_version(asker, &old, &new, version.token());
                renamed.await.map_err(of_version)
            })
        });
        renamed.await.map_err(|refusal| tree_error(&refusal, from))
    }

    async fn remove_version(&self, path: &Path, version: &FileVersion) -> Result<()> {
        self.needs(self.tree.features.delete, path, "deleting")?;
        let (wire, version) = (wire_path(path)?, version.clone());
        let removed = self.call(Urgency::Short, move |store, asker| {
            Box::pin(async move {
                let removed = store.remove_version(asker, &wire, version.token());
                removed.await.map_err(of_version)
            })
        });
        removed.await.map_err(|refusal| tree_error(&refusal, path))
    }
}

#[cfg(test)]
#[path = "versions_tests.rs"]
mod tests;
