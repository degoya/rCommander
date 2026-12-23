//! A tree of files of either kind, compiled and linked: what a file system (RC-120-41) and a
//! connection (RC-130-09) have in common. A [`Kind`] says which manifest it takes and what is
//! linked; [`Tree::open`]'s `prepare` puts into a fresh store what the kind's own interfaces answer
//! from (for a connection the form's fields and the grant of `http`).

use std::sync::{Arc, atomic::AtomicBool};

use rc_plugin_types::{Failure, FailureKind};
use wasmtime::component::{InstancePre, Linker};

use super::{FilesystemOptions, guest::TreeIndices, session::FilesystemSession};
use crate::{
    PluginIdentity,
    calls::Calls,
    failure::{self, codes},
    manifest::{
        FilesystemSection, PluginManifest, PluginType, resolve_settings, validate_manifest,
    },
    runtime::{PluginStoreState, SandboxEngine},
    viewer::{Ended, bounded},
};

/// One kind with a `filesystem` export.
pub(super) struct Kind {
    /// The manifest's `plugin_type`.
    pub(super) plugin_type: PluginType,
    /// The same as the execution records carry it.
    pub(super) name: &'static str,
    /// Links every interface the kind is made of and its manifest grants, and nothing else.
    pub(super) link: fn(&mut Linker<PluginStoreState>, &PluginManifest) -> wasmtime::Result<()>,
}

pub(super) struct Tree {
    pub(super) calls: Calls,
    pub(super) section: FilesystemSection,
    pre: InstancePre<PluginStoreState>,
    indices: TreeIndices,
    settings: Vec<(String, String)>,
}

impl Tree {
    pub(super) fn new(
        manifest: &PluginManifest,
        component: &[u8],
        options: FilesystemOptions,
        kind: &Kind,
    ) -> Result<Self, Failure> {
        let invalid = || failure::coded(FailureKind::BadData, codes::PLUGIN_INVALID);
        validate_manifest(manifest).map_err(|error| {
            tracing::debug!(error = %format!("{error:#}"), "a file tree's manifest is refused");
            invalid()
        })?;
        let Some(section) = manifest
            .filesystem
            .as_ref()
            .filter(|_| manifest.plugin_type == kind.plugin_type)
        else {
            return Err(invalid());
        };
        let sandbox = SandboxEngine::new(manifest.limits, manifest.timeout_milliseconds())
            .map_err(failure::host_failed)?;
        let component = sandbox.compile_component(component, manifest)?;
        let mut linker = Linker::new(sandbox.engine());
        (kind.link)(&mut linker, manifest).map_err(failure::host_failed)?;
        let pre = linker.instantiate_pre(&component).map_err(|error| {
            tracing::debug!(%error, "a file tree's component does not link");
            failure::coded(FailureKind::AccessDenied, codes::PLUGIN_DENIED)
        })?;
        let indices =
            TreeIndices::new(&component, &manifest.api_version, manifest.knows_versions())
                .ok_or_else(|| {
                    tracing::debug!("a component is not a file tree of its manifest's contract");
                    invalid()
                })?;
        Ok(Self {
            calls: Calls {
                identity: PluginIdentity {
                    id: manifest.id.clone(),
                    name: manifest.name.clone(),
                    version: manifest.version.clone(),
                    plugin_type: kind.name,
                },
                sandbox,
                log: options.log,
                health: options.health,
            },
            section: section.clone(),
            pre,
            indices,
            settings: resolve_settings(&manifest.settings, &options.settings),
        })
    }

    /// A session over a fresh store, `prepare`d before the component starts in it.
    pub(super) async fn open(
        self: &Arc<Self>,
        cancel: Arc<AtomicBool>,
        prepare: impl FnOnce(&mut PluginStoreState) + Send,
    ) -> Result<FilesystemSession, Failure> {
        self.calls
            .recorded("open", self.open_in_store(cancel, prepare))
            .await
    }

    async fn open_in_store(
        self: &Arc<Self>,
        cancel: Arc<AtomicBool>,
        prepare: impl FnOnce(&mut PluginStoreState) + Send,
    ) -> Result<FilesystemSession, Failure> {
        let calls = &self.calls;
        let mut store = calls
            .sandbox
            .create_store(
                &calls.identity.id,
                &calls.identity.version,
                Arc::clone(&cancel),
            )
            .map_err(failure::host_failed)?;
        store.data_mut().settings = self.settings.clone();
        prepare(store.data_mut());
        calls
            .sandbox
            .begin_call(&mut store, "open")
            .map_err(failure::host_failed)?;
        let instantiated = async {
            let instance = self.pre.instantiate_async(&mut store).await?;
            self.indices.load(&mut store, &instance)
        };
        match bounded(calls.wall_clock(), instantiated).await {
            Ended::Returned(guest) => Ok(FilesystemSession::new(
                Arc::clone(self),
                store,
                guest,
                cancel,
            )),
            Ended::Trapped(error) => Err(failure::stopped(Some(&error), store.data().cancelled())),
            Ended::OverTime => Err(failure::stopped(None, store.data().cancelled())),
        }
    }
}
