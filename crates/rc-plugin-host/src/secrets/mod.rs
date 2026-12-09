//! The secrets kind (RC-100-33): a password manager compiled and linked, asked whether it
//! answers, for the entries matching a query and for the secret of one entry.
//!
//! Built like the viewer kind (`viewer/mod.rs`): the manifest checked, the component compiled with
//! its imports held to the grant, linked by hand under the manifest's contract version, one fresh
//! store per call. A store lives for one call, so a source keeps nothing between them. The value
//! `get` answers leaves this module only as a [`SecretString`]; who it goes to and that it is
//! scrubbed from every answer afterwards is the engine's (RC-100-34).
//!
//! A PAM system (`[secrets] checkout = true`, contract 0.5.0; RC-100-38) lends its secret instead:
//! [`SecretsPlugin::checkout`] answers a [`Lease`], its value as secret as `get`'s, and
//! [`SecretsPlugin::checkin`] gives it back. A source whose manifest does not say so, or a
//! component of an earlier contract, is asked neither (`not-supported`, `plugin_invalid`).

use std::sync::{Arc, atomic::AtomicBool};

use rc_plugin_api::secrets::{SecretEntry, SecretField, SourceState};
use rc_plugin_types::{Failure, FailureKind};
use secrecy::SecretString;
use wasmtime::{Store, component::InstancePre, component::Linker};

use crate::{
    ExecutionLog, PluginHealth, PluginIdentity,
    calls::Calls,
    failure::{self, codes},
    http::HttpGrant,
    link::link_secrets,
    manifest::{PluginManifest, PluginType, net_http, resolve_settings, validate_manifest},
    runtime::{PluginStoreState, SandboxEngine, http_granted, settings_granted},
    viewer::{Ended, bounded, infallible, settle},
};

mod guest;
mod validate;

use guest::{SecretsGuest, SecretsIndices};
pub use validate::{
    Lease, MAX_ENTRY_ID_CHARS, MAX_ENTRY_TEXT_CHARS, MAX_ENTRY_TITLE_CHARS, MAX_QUERY_CHARS,
    MAX_REASON_CHARS, MAX_SEARCH_ENTRIES, MAX_SECRET_BYTES,
};

/// What the settings decide about a secret source's calls, and where its records and its health
/// live.
#[derive(Clone, Debug, Default)]
pub struct SecretsOptions {
    pub log: Arc<ExecutionLog>,
    /// Shared by every version of the plugin, so a suspension holds across them.
    pub health: Arc<PluginHealth>,
    /// The person's stored values of the plugin's own settings, as for a viewer (RC-100-14).
    pub settings: Vec<(String, String)>,
    /// Loopback ports no plugin reaches whatever its manifest grants: rCommander's MCP port.
    pub refused_ports: Vec<u16>,
}

/// A secret source compiled and linked, ready to be asked.
pub struct SecretsPlugin {
    shared: Arc<Shared>,
}

struct Shared {
    calls: Calls,
    pre: InstancePre<PluginStoreState>,
    indices: SecretsIndices,
    settings: Vec<(String, String)>,
    http: Option<HttpGrant>,
    /// `[secrets] checkout = true`: a PAM system, asked to lend rather than to get.
    lends: bool,
}

impl SecretsPlugin {
    /// Compiles a verified package's component against the secrets world.
    ///
    /// Refused as a viewer is (`viewer/mod.rs`): an invalid manifest or a component of another
    /// world (`plugin_invalid`), an import the manifest does not grant (`plugin_denied`).
    /// Compiling takes Cranelift's time on a cache miss; call it off the UI thread.
    pub fn new(
        manifest: &PluginManifest,
        component: &[u8],
        options: SecretsOptions,
    ) -> Result<Self, Failure> {
        let invalid = || failure::coded(FailureKind::BadData, codes::PLUGIN_INVALID);
        validate_manifest(manifest).map_err(|error| {
            tracing::debug!(error = %format!("{error:#}"), "a secret source's manifest is refused");
            invalid()
        })?;
        if manifest.plugin_type != PluginType::Secrets {
            return Err(invalid());
        }
        let sandbox = SandboxEngine::new(manifest.limits, manifest.timeout_milliseconds())
            .map_err(failure::host_failed)?;
        let component = sandbox.compile_component(component, manifest)?;
        let mut linker = Linker::new(sandbox.engine());
        link_secrets(
            &mut linker,
            &manifest.api_version,
            settings_granted(manifest),
            http_granted(manifest),
        )
        .map_err(failure::host_failed)?;
        let pre = linker.instantiate_pre(&component).map_err(|error| {
            tracing::debug!(%error, "a secret source's component does not link");
            failure::coded(FailureKind::AccessDenied, codes::PLUGIN_DENIED)
        })?;
        let indices = SecretsIndices::new(&component, &manifest.api_version).ok_or_else(|| {
            tracing::debug!("a component is not a secret source of its manifest's contract");
            invalid()
        })?;
        let lends = manifest.lends_secrets();
        if lends && !indices.lends() {
            tracing::debug!("a lending source's component exports no checkout");
            return Err(invalid());
        }
        let http = net_http(manifest)
            .map_err(|_| invalid())?
            // A port no plugin reaches is refused here, once: no grant, so `http` stays linked
            // and denies every request (RC-080-52).
            .filter(|grant| !options.refused_ports.contains(&grant.loopback))
            .map(|grant| {
                HttpGrant::new(
                    grant.loopback,
                    manifest.limits.max_response_bytes,
                    sandbox.timeout(),
                )
            })
            .transpose()?;
        Ok(Self {
            shared: Arc::new(Shared {
                calls: Calls {
                    identity: PluginIdentity {
                        id: manifest.id.clone(),
                        name: manifest.name.clone(),
                        version: manifest.version.clone(),
                        plugin_type: "secrets",
                    },
                    sandbox,
                    log: options.log,
                    health: options.health,
                },
                pre,
                indices,
                settings: resolve_settings(&manifest.settings, &options.settings),
                http,
                lends,
            }),
        })
    }

    /// Whether the source lends its secret for a session (`[secrets] checkout = true`): the
    /// engine asks [`Self::checkout`] then, never [`Self::get`].
    #[must_use]
    pub fn lends(&self) -> bool {
        self.shared.lends
    }

    /// The plugin as its calls see it.
    fn calls(&self) -> &Calls {
        &self.shared.calls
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

    /// Whether the manager answers now: ready, locked, unreachable, or the plugin unlicensed.
    pub async fn status(&self) -> Result<SourceState, Failure> {
        self.calls()
            .recorded("status", async {
                let (mut store, guest) = self.enter("status").await?;
                let ended = bounded(self.calls().wall_clock(), guest.call_status(&mut store)).await;
                settle(infallible(ended), false, &mut false).map(validate::state)
            })
            .await
    }

    /// At most `limit` (and [`MAX_SEARCH_ENTRIES`]) entries matching `query`: titles, users and
    /// addresses, never a value.
    pub async fn search(&self, query: &str, limit: u32) -> Result<Vec<SecretEntry>, Failure> {
        if query.chars().count() > MAX_QUERY_CHARS {
            return Err(failure::coded(
                FailureKind::BadData,
                codes::PLUGIN_REQUEST_TOO_LARGE,
            ));
        }
        let limit = limit.min(MAX_SEARCH_ENTRIES);
        self.calls()
            .recorded("search", async {
                let (mut store, guest) = self.enter("search").await?;
                let ended = bounded(
                    self.calls().wall_clock(),
                    guest.call_search(&mut store, query, limit),
                )
                .await;
                validate::entries(settle(ended, false, &mut false)?, limit)
            })
            .await
    }

    /// The secret `field` of entry `id`, an id a search handed out.
    pub async fn get(&self, id: &str, field: SecretField) -> Result<SecretString, Failure> {
        if !validate::entry_id(id) {
            return Err(failure::coded(
                FailureKind::BadData,
                codes::PLUGIN_REQUEST_TOO_LARGE,
            ));
        }
        self.calls()
            .recorded("get", async {
                let (mut store, guest) = self.enter("get").await?;
                let ended = bounded(
                    self.calls().wall_clock(),
                    guest.call_get(&mut store, id, validate::field(field)),
                )
                .await;
                validate::secret(settle(ended, false, &mut false)?)
            })
            .await
    }

    /// Lends the secret `field` of entry `id` for a session, with the person's `reason` when the
    /// system asked for one (`rc_plugin_api::secrets::REASON_REQUIRED`).
    pub async fn checkout(
        &self,
        id: &str,
        field: SecretField,
        reason: Option<&str>,
    ) -> Result<Lease, Failure> {
        if !self.shared.lends {
            return Err(Failure::new(FailureKind::NotSupported));
        }
        if !validate::entry_id(id) || reason.is_some_and(|reason| !validate::reason(reason)) {
            return Err(failure::coded(
                FailureKind::BadData,
                codes::PLUGIN_REQUEST_TOO_LARGE,
            ));
        }
        self.calls()
            .recorded("checkout", async {
                let (mut store, guest) = self.enter("checkout").await?;
                let ended = bounded(
                    self.calls().wall_clock(),
                    guest.call_checkout(&mut store, id, validate::field(field), reason),
                )
                .await;
                validate::lease(settle(ended, false, &mut false)?)
            })
            .await
    }

    /// Gives the lease `lease_id` back, one [`Self::checkout`] handed out.
    pub async fn checkin(&self, lease_id: &str) -> Result<(), Failure> {
        if !self.shared.lends {
            return Err(Failure::new(FailureKind::NotSupported));
        }
        if !validate::entry_id(lease_id) {
            return Err(failure::coded(
                FailureKind::BadData,
                codes::PLUGIN_REQUEST_TOO_LARGE,
            ));
        }
        self.calls()
            .recorded("checkin", async {
                let (mut store, guest) = self.enter("checkin").await?;
                let ended = bounded(
                    self.calls().wall_clock(),
                    guest.call_checkin(&mut store, lease_id),
                )
                .await;
                settle(ended, false, &mut false)
            })
            .await
    }

    /// A fresh store for one call, the call begun and the component instantiated in it.
    async fn enter(
        &self,
        operation: &'static str,
    ) -> Result<(Store<PluginStoreState>, SecretsGuest), Failure> {
        let shared = &self.shared;
        let mut store = shared
            .calls
            .sandbox
            .create_store(
                &shared.calls.identity.id,
                &shared.calls.identity.version,
                Arc::new(AtomicBool::new(false)),
            )
            .map_err(failure::host_failed)?;
        store.data_mut().settings = shared.settings.clone();
        store.data_mut().http = shared.http.clone();
        shared
            .calls
            .sandbox
            .begin_call(&mut store, operation)
            .map_err(failure::host_failed)?;
        let instantiated = async {
            let instance = shared.pre.instantiate_async(&mut store).await?;
            shared.indices.load(&mut store, &instance)
        };
        match bounded(self.calls().wall_clock(), instantiated).await {
            Ended::Returned(guest) => Ok((store, guest)),
            Ended::Trapped(error) => Err(failure::stopped(Some(&error), false)),
            Ended::OverTime => Err(failure::stopped(None, false)),
        }
    }
}

#[cfg(test)]
#[path = "secrets_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "checkout_tests.rs"]
mod checkout_tests;
