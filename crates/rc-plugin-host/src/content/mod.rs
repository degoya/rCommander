//! The content kind (RC-120-42; Total Commander's WDX): a plugin that reads fields from the files
//! its `[match]` claims - an image's width, a document's author - for the columns of a column set
//! and for sorting by them.
//!
//! Built like the compare kind (`compare/mod.rs`): the manifest checked, the component compiled
//! with its imports held to `source` (and `settings` when declared), linked by hand under the
//! manifest's contract version. `fields` runs in a store of its own; the values are read through
//! a [`ContentSession`], one store per panel folder, one file per call. What it answers is
//! checked by `validate.rs`: a broken value fails alone, a broken list as a whole.

use std::{
    sync::{Arc, atomic::AtomicBool},
    time::Duration,
};

use rc_plugin_api::content::Field;
use rc_plugin_types::{Failure, FailureKind};
use wasmtime::{Store, component::InstancePre, component::Linker};

use crate::{
    DEFAULT_CONTENT_TIMEOUT_MILLISECONDS, DEFAULT_TIMEOUT_MILLISECONDS, ExecutionLog, MatchSection,
    PluginHealth, PluginIdentity,
    calls::{Calls, WALL_CLOCK_FACTOR},
    failure::{self, codes},
    link::link_compare,
    manifest::{PluginManifest, PluginType, resolve_settings, validate_manifest},
    runtime::{PluginStoreState, SandboxEngine, settings_granted},
    viewer::{Ended, bounded, infallible, settle},
};

mod guest;
mod session;
mod validate;

use guest::{ContentGuest, ContentIndices};
pub use session::ContentSession;
pub(crate) use validate::datetime;

/// The compute time of `fields`, whatever the manifest's `timeout_milliseconds`: it is asked once
/// per installed version, not per file.
const FIELDS_TIMEOUT: Duration = Duration::from_millis(DEFAULT_TIMEOUT_MILLISECONDS);

/// What the engine decides about a content plugin's calls, and where its records and its health
/// live.
#[derive(Clone, Debug, Default)]
pub struct ContentOptions {
    pub log: Arc<ExecutionLog>,
    /// Shared by every version of the plugin, so a suspension holds across them.
    pub health: Arc<PluginHealth>,
    /// The person's stored values of the plugin's own settings, as for a viewer (RC-100-14).
    pub settings: Vec<(String, String)>,
}

/// A content plugin compiled and linked, ready to read fields.
pub struct ContentPlugin {
    shared: Arc<Shared>,
}

struct Shared {
    calls: Calls,
    matching: MatchSection,
    /// `[content] prefix`.
    prefix: String,
    pre: InstancePre<PluginStoreState>,
    indices: ContentIndices,
    settings: Vec<(String, String)>,
}

impl ContentPlugin {
    /// Compiles a verified package's component against the content world.
    ///
    /// Refused as every kind is: an invalid manifest or a component of another world
    /// (`plugin_invalid`), an import the manifest does not grant (`plugin_denied`). Compiling
    /// takes Cranelift's time on a cache miss; call it off the UI thread.
    pub fn new(
        manifest: &PluginManifest,
        component: &[u8],
        options: ContentOptions,
    ) -> Result<Self, Failure> {
        let invalid = || failure::coded(FailureKind::BadData, codes::PLUGIN_INVALID);
        validate_manifest(manifest).map_err(|error| {
            tracing::debug!(error = %format!("{error:#}"), "a content plugin's manifest is refused");
            invalid()
        })?;
        let Some(content) = manifest
            .content
            .as_ref()
            .filter(|_| manifest.plugin_type == PluginType::Content)
        else {
            return Err(invalid());
        };
        let sandbox = SandboxEngine::new(manifest.limits, manifest.timeout_milliseconds())
            .map_err(failure::host_failed)?;
        let component = sandbox.compile_component(component, manifest)?;
        let mut linker = Linker::new(sandbox.engine());
        // Made of what a compare plugin is made of: `host`, `source`, `settings` when granted.
        link_compare(
            &mut linker,
            &manifest.api_version,
            settings_granted(manifest),
        )
        .map_err(failure::host_failed)?;
        let pre = linker.instantiate_pre(&component).map_err(|error| {
            tracing::debug!(%error, "a content plugin's component does not link");
            failure::coded(FailureKind::AccessDenied, codes::PLUGIN_DENIED)
        })?;
        let indices = ContentIndices::new(&component, &manifest.api_version).ok_or_else(|| {
            tracing::debug!("a component is not a content plugin of its manifest's contract");
            invalid()
        })?;
        Ok(Self {
            shared: Arc::new(Shared {
                calls: Calls {
                    identity: PluginIdentity {
                        id: manifest.id.clone(),
                        name: manifest.name.clone(),
                        version: manifest.version.clone(),
                        plugin_type: "content",
                    },
                    sandbox,
                    log: options.log,
                    health: options.health,
                },
                matching: manifest.matching.clone(),
                prefix: content.prefix.clone(),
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

    /// The name its fields go by outside the plugin: `[content] prefix`.
    #[must_use]
    pub fn prefix(&self) -> &str {
        &self.shared.prefix
    }

    /// Whether the plugin's `[match]` claims a file named `file_name` of `size` bytes starting
    /// with `head`; decided without running the plugin.
    #[must_use]
    pub fn claims(&self, file_name: &str, head: &[u8], size: u64) -> bool {
        self.shared.matching.matches(file_name, head, size)
    }

    /// The plugin's fields, checked: at most [`rc_plugin_api::content::MAX_FIELDS`], every key of
    /// `a-z0-9_` and there once. One broken field refuses the whole list (`plugin_bad_output`).
    pub async fn fields(&self) -> Result<Vec<Field>, Failure> {
        let shared = &self.shared;
        shared
            .calls
            .recorded("fields", async {
                let (mut store, guest) = shared.enter("fields", FIELDS_TIMEOUT).await?;
                let wall = FIELDS_TIMEOUT * WALL_CLOCK_FACTOR;
                let ended = bounded(wall, guest.call_fields(&mut store)).await;
                validate::fields(settle(infallible(ended), false, &mut false)?)
            })
            .await
    }

    /// A store of the plugin to read values in, kept by the caller for one panel folder.
    pub async fn session(&self) -> Result<ContentSession, Failure> {
        let shared = &self.shared;
        shared
            .calls
            .recorded("session", async {
                let (store, guest) = shared
                    .enter("session", shared.calls.sandbox.timeout())
                    .await?;
                Ok(ContentSession::new(Arc::clone(shared), store, guest))
            })
            .await
    }
}

impl Shared {
    /// The compute time of one `get`: the slow pass takes the manifest's, the first pass at most
    /// [`DEFAULT_CONTENT_TIMEOUT_MILLISECONDS`] of it.
    fn get_timeout(&self, slow_allowed: bool) -> Duration {
        let manifest = self.calls.sandbox.timeout();
        if slow_allowed {
            manifest
        } else {
            manifest.min(Duration::from_millis(DEFAULT_CONTENT_TIMEOUT_MILLISECONDS))
        }
    }

    /// A fresh store with the plugin's limits and settings, the call `operation` begun with
    /// `timeout` and the component instantiated in it.
    async fn enter(
        &self,
        operation: &'static str,
        timeout: Duration,
    ) -> Result<(Store<PluginStoreState>, ContentGuest), Failure> {
        let mut store = self
            .calls
            .sandbox
            .create_store(
                &self.calls.identity.id,
                &self.calls.identity.version,
                Arc::new(AtomicBool::new(false)),
            )
            .map_err(failure::host_failed)?;
        store.data_mut().settings = self.settings.clone();
        self.calls
            .sandbox
            .begin_call_within(&mut store, operation, timeout)
            .map_err(failure::host_failed)?;
        let instantiated = async {
            let instance = self.pre.instantiate_async(&mut store).await?;
            self.indices.load(&mut store, &instance)
        };
        match bounded(timeout * WALL_CLOCK_FACTOR, instantiated).await {
            Ended::Returned(guest) => Ok((store, guest)),
            Ended::Trapped(error) => Err(failure::stopped(Some(&error), false)),
            Ended::OverTime => Err(failure::stopped(None, false)),
        }
    }
}

#[cfg(test)]
#[path = "content_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "hostile_tests.rs"]
mod hostile_tests;
