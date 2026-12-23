//! The packer kind (RC-120-40; Total Commander's WCX): a plugin that reads an archive format
//! rCommander has not built in and, with its manifest's `features`, writes it.
//!
//! Built like the other kinds: the manifest checked, the component compiled with its imports held
//! to what a packer is made of, linked by hand under the manifest's contract version. Reading is
//! a [`PackerSession`] - one store per opened archive, as a viewer's document has one -, writing
//! (`write.rs`) one fresh store per `pack` or `delete`. The plugin reaches the archive file, the
//! sinks of the entries it was asked for and the files it was asked to pack, each a handle the
//! host opened (`call.rs`); it never sees a path.
//!
//! What a packer answers is untrusted, and so is the archive it read it from. This crate holds
//! the counts, sizes and lengths (`validate.rs`, `call.rs`); what an entry's name means is
//! decided by `rc_vfs::archive`, the code zip and 7z go through, where the engine hands the
//! listing on (`docs/plugins.md`, "Packer (WCX)").

use std::sync::{Arc, atomic::AtomicBool};

use rc_plugin_api::packer::PackerFeature;
use rc_plugin_types::{Failure, FailureKind};
use wasmtime::{Store, component::InstancePre, component::Linker};

use crate::{
    ExecutionLog, MatchSection, PluginHealth, PluginIdentity,
    calls::Calls,
    failure::{self, codes},
    manifest::{PluginManifest, PluginType, resolve_settings, validate_manifest},
    runtime::{PluginStoreState, SandboxEngine, settings_granted},
    streams::SourceReader,
    viewer::{Ended, bounded, settle},
};

mod call;
mod guest;
mod link;
mod session;
mod validate;
mod write;

pub(crate) use call::PackerCall;
pub use call::{EntrySinks, PackSources};
use guest::{PackerGuest, PackerIndices};
pub use session::PackerSession;
pub(crate) use session::unbounded;
pub use validate::{MAX_FOLDER_BYTES, MAX_NAME_BYTES};
pub use write::{DeleteRequest, PackRequest};

/// What the engine decides about a packer's calls, and where its records and its health live.
#[derive(Clone, Debug, Default)]
pub struct PackerOptions {
    pub log: Arc<ExecutionLog>,
    /// Shared by every version of the plugin, so a suspension holds across them.
    pub health: Arc<PluginHealth>,
    /// The person's stored values of the plugin's own settings, as for a viewer (RC-100-14).
    pub settings: Vec<(String, String)>,
}

/// A packer plugin compiled and linked, ready to open archives.
pub struct PackerPlugin {
    shared: Arc<Shared>,
}

struct Shared {
    calls: Calls,
    matching: MatchSection,
    /// `[packer] format`.
    format: String,
    /// `[packer] features`.
    features: Vec<PackerFeature>,
    pre: InstancePre<PluginStoreState>,
    indices: PackerIndices,
    settings: Vec<(String, String)>,
}

impl PackerPlugin {
    /// Compiles a verified package's component against the packer world.
    ///
    /// Refused as every kind is: an invalid manifest or a component of another world
    /// (`plugin_invalid`), an import the manifest does not grant (`plugin_denied`). Compiling
    /// takes Cranelift's time on a cache miss; call it off the UI thread.
    pub fn new(
        manifest: &PluginManifest,
        component: &[u8],
        options: PackerOptions,
    ) -> Result<Self, Failure> {
        let invalid = || failure::coded(FailureKind::BadData, codes::PLUGIN_INVALID);
        validate_manifest(manifest).map_err(|error| {
            tracing::debug!(error = %format!("{error:#}"), "a packer's manifest is refused");
            invalid()
        })?;
        let Some(packer) = manifest
            .packer
            .as_ref()
            .filter(|_| manifest.plugin_type == PluginType::Packer)
        else {
            return Err(invalid());
        };
        let sandbox = SandboxEngine::new(manifest.limits, manifest.timeout_milliseconds())
            .map_err(failure::host_failed)?;
        let component = sandbox.compile_component(component, manifest)?;
        let mut linker = Linker::new(sandbox.engine());
        link::link_packer(
            &mut linker,
            &manifest.api_version,
            settings_granted(manifest),
        )
        .map_err(failure::host_failed)?;
        let pre = linker.instantiate_pre(&component).map_err(|error| {
            tracing::debug!(%error, "a packer's component does not link");
            failure::coded(FailureKind::AccessDenied, codes::PLUGIN_DENIED)
        })?;
        let indices = PackerIndices::new(&component, &manifest.api_version).ok_or_else(|| {
            tracing::debug!("a component is not a packer of its manifest's contract");
            invalid()
        })?;
        Ok(Self {
            shared: Arc::new(Shared {
                calls: Calls {
                    identity: PluginIdentity {
                        id: manifest.id.clone(),
                        name: manifest.name.clone(),
                        version: manifest.version.clone(),
                        plugin_type: "packer",
                    },
                    sandbox,
                    log: options.log,
                    health: options.health,
                },
                matching: manifest.matching.clone(),
                format: packer.format.clone(),
                features: packer.features.clone(),
                pre,
                indices,
                settings: resolve_settings(&manifest.settings, &options.settings),
            }),
        })
    }

    #[must_use]
    pub fn identity(&self) -> &PluginIdentity {
        &self.shared.calls.identity
    }

    /// The failure count and suspension; the person's Resume is [`PluginHealth::resume`].
    #[must_use]
    pub fn health(&self) -> &Arc<PluginHealth> {
        &self.shared.calls.health
    }

    #[must_use]
    pub fn execution_log(&self) -> &Arc<ExecutionLog> {
        &self.shared.calls.log
    }

    /// The format's name: `[packer] format`.
    #[must_use]
    pub fn format(&self) -> &str {
        &self.shared.format
    }

    /// Whether the manifest's `features` name `feature`.
    #[must_use]
    pub fn has(&self, feature: PackerFeature) -> bool {
        self.shared.features.contains(&feature)
    }

    /// Whether the plugin's `[match]` claims a file named `file_name` of `size` bytes starting
    /// with `head`; decided without running the plugin.
    #[must_use]
    pub fn claims(&self, file_name: &str, head: &[u8], size: u64) -> bool {
        self.shared.matching.matches(file_name, head, size)
    }

    /// Opens `archive` in a store that lives as long as the returned session. `password` is what
    /// a person typed for this archive, if anything; the plugin answers `wrong-password` when it
    /// needs one or the one given does not fit. An archive announcing more than `max_entries`
    /// entries is refused (`plugin_archive_too_large`), as is one that lists more. `cancel` is the
    /// caller's flag, as for a viewer's document.
    pub async fn open(
        &self,
        archive: Arc<dyn SourceReader>,
        password: Option<&str>,
        max_entries: u64,
        cancel: Arc<AtomicBool>,
    ) -> Result<PackerSession, Failure> {
        self.shared
            .calls
            .recorded(
                "open",
                self.open_in_store(archive, password, max_entries, cancel),
            )
            .await
    }

    async fn open_in_store(
        &self,
        archive: Arc<dyn SourceReader>,
        password: Option<&str>,
        max_entries: u64,
        cancel: Arc<AtomicBool>,
    ) -> Result<PackerSession, Failure> {
        let shared = &self.shared;
        let (mut store, guest) = shared.enter("open", Arc::clone(&cancel)).await?;
        let src = store.data_mut().streams.add_source(archive);
        let wall = shared.calls.wall_clock();
        let ended = bounded(
            wall,
            guest.call_open(&mut store, src, password.map(str::to_owned)),
        )
        .await;
        let cancelled = store.data().cancelled();
        let raw = settle(ended, cancelled, &mut false)?;
        let info = validate::info(raw, max_entries)?;
        Ok(PackerSession {
            shared: Arc::clone(shared),
            store,
            guest,
            info,
            max_entries,
            sizes: Vec::new(),
            listed_all: false,
            cancel,
            closed: false,
        })
    }
}

impl Shared {
    /// A fresh store with the plugin's limits, `cancel` and its settings, the call `operation`
    /// begun and the component instantiated in it.
    async fn enter(
        &self,
        operation: &'static str,
        cancel: Arc<AtomicBool>,
    ) -> Result<(Store<PluginStoreState>, PackerGuest), Failure> {
        let mut store = self
            .calls
            .sandbox
            .create_store(
                &self.calls.identity.id,
                &self.calls.identity.version,
                cancel,
            )
            .map_err(failure::host_failed)?;
        store.data_mut().settings = self.settings.clone();
        self.calls
            .sandbox
            .begin_call(&mut store, operation)
            .map_err(failure::host_failed)?;
        let instantiated = async {
            let instance = self.pre.instantiate_async(&mut store).await?;
            self.indices.load(&mut store, &instance)
        };
        match bounded(self.calls.wall_clock(), instantiated).await {
            Ended::Returned(guest) => Ok((store, guest)),
            Ended::Trapped(error) => Err(failure::stopped(Some(&error), store.data().cancelled())),
            Ended::OverTime => Err(failure::stopped(None, store.data().cancelled())),
        }
    }
}

#[cfg(test)]
#[path = "packer_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "hostile_tests.rs"]
mod hostile_tests;
