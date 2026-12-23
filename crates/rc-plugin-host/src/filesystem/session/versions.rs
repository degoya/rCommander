//! The calls about one version of a file (contract 0.10.0, RC-130-13): which one is there, and what
//! is done to that one alone.
//!
//! The version is the plugin's token. The host holds its form (`validate::version`), hands it back
//! as it was given and compares nothing itself; no record and no failure of the host's names it.
//! While another version is there the plugin fails with `version.changed`
//! ([`rc_plugin_api::filesystem::is_version_changed`]), which is an answer and no malfunction.

use std::sync::Arc;

use rc_plugin_api::filesystem::FilesystemFeature;
use rc_plugin_types::{Failure, FailureKind};
use wasmtime::Store;

use super::{
    super::{Asker, guest::VersionGuest, questions::ASK_TIME_BUDGET, validate},
    FilesystemSession, Reading,
};
use crate::{
    failure::{self, codes},
    packer::unbounded,
    runtime::PluginStoreState,
    streams::{SinkWriter, SourceReader},
    viewer::bounded,
};

impl FilesystemSession {
    /// Whether the plugin is asked for versions: one built against contract 0.10.0 or later.
    #[must_use]
    pub fn knows_versions(&self) -> bool {
        self.guest.versions.is_some()
    }

    /// The version of the file now at `path`; `None` when the plugin does not know one, and for one
    /// built before contract 0.10.0, which is not called. A version that is empty, longer than 256
    /// characters or not printable ASCII is refused (`plugin_bad_output`, `version`).
    pub async fn stat_version(
        &mut self,
        asker: &Arc<dyn Asker>,
        path: &str,
    ) -> Result<Option<String>, Failure> {
        if !self.knows_versions() {
            return Ok(None);
        }
        let (invocation, _running) = self.start("stat-version", asker).await?;
        let wall = self.wall();
        let (versions, store) = self.versions()?;
        let ended = bounded(wall, versions.call_stat(store, path.to_owned())).await;
        let result = self.settle(ended).and_then(validate::version);
        self.end(invocation, result)
    }

    /// `length` bytes of `version` of `path` from `offset` into `out`, by the rules of
    /// [`Self::read`]; answers how many arrived, which is fewer when that version ends before.
    pub async fn read_version(
        &mut self,
        asker: &Arc<dyn Asker>,
        path: &str,
        version: &str,
        offset: u64,
        length: u64,
        out: Box<dyn SinkWriter>,
    ) -> Result<u64, Failure> {
        self.versions()?;
        let reading = Reading {
            path: path.to_owned(),
            version: Some(version.to_owned()),
            offset,
            length: Some(length),
        };
        self.read_into(asker, "read-version", reading, length, out)
            .await
    }

    /// [`Self::write`] in the mode `Truncate` over a file of `version`. Needs `Write`.
    pub async fn write_version(
        &mut self,
        asker: &Arc<dyn Asker>,
        path: &str,
        version: &str,
        src: Arc<dyn SourceReader>,
    ) -> Result<(), Failure> {
        self.needs(FilesystemFeature::Write)?;
        self.versions()?;
        let (invocation, _running) = self.start("write-version", asker).await?;
        let idle = self.tree.calls.sandbox.timeout();
        let state = self.store.data_mut();
        state.bulk(idle);
        let handle = state.streams.add_source(src);
        let (versions, store) = self.versions()?;
        let call = versions.call_write(store, path.to_owned(), version.to_owned(), handle);
        let ended = unbounded(call).await;
        // The handle was this call's: the next one cannot read this file.
        self.store.data_mut().streams.remove_source(handle);
        let result = self.settle(ended);
        self.end(invocation, result)
    }

    /// [`Self::rename`] onto a file `new` of `version`, which it replaces. Needs `Rename`.
    pub async fn rename_version(
        &mut self,
        asker: &Arc<dyn Asker>,
        old: &str,
        new: &str,
        version: &str,
    ) -> Result<(), Failure> {
        self.needs(FilesystemFeature::Rename)?;
        self.versions()?;
        let (invocation, _running) = self.start("rename-version", asker).await?;
        let wall = self.wall();
        let (versions, store) = self.versions()?;
        let call = versions.call_rename(store, old.to_owned(), new.to_owned(), version.to_owned());
        let ended = bounded(wall, call).await;
        let result = self.settle(ended);
        self.end(invocation, result)
    }

    /// [`Self::remove_file`] of a file of `version`. Needs `Delete`.
    pub async fn remove_version(
        &mut self,
        asker: &Arc<dyn Asker>,
        path: &str,
        version: &str,
    ) -> Result<(), Failure> {
        self.needs(FilesystemFeature::Delete)?;
        self.versions()?;
        let (invocation, _running) = self.start("remove-version", asker).await?;
        let wall = self.wall();
        let (versions, store) = self.versions()?;
        let call = versions.call_remove(store, path.to_owned(), version.to_owned());
        let ended = bounded(wall, call).await;
        let result = self.settle(ended);
        self.end(invocation, result)
    }

    /// The wall clock of a small call, with room for the person's time (`small_call!`).
    fn wall(&self) -> std::time::Duration {
        self.tree.calls.wall_clock() + ASK_TIME_BUDGET
    }

    /// The exports about a version and the store they run in; `plugin_feature_missing` for a
    /// plugin built before contract 0.10.0, which never handed one out.
    fn versions(&mut self) -> Result<(&VersionGuest, &mut Store<PluginStoreState>), Failure> {
        let Some(versions) = &self.guest.versions else {
            return Err(
                failure::coded(FailureKind::NotSupported, codes::PLUGIN_FEATURE_MISSING)
                    .with_param("feature", "stat-version"),
            );
        };
        Ok((versions, &mut self.store))
    }
}
