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
//!
//! From contract 0.9.0 on (RC-130-11) such a source is told the server the secret is for
//! (`checkout-for`, in place of `checkout`) and may lend an account with it; and any secret
//! source may ask for an address the person enters, its access there named as markers
//! (`network.rs`).

use std::sync::{Arc, atomic::AtomicBool};

use rc_plugin_api::secrets::{LeaseTarget, SecretEntry, SecretField, SourceState};
use rc_plugin_types::{Failure, FailureKind};
use secrecy::SecretString;
use wasmtime::{Store, component::InstancePre, component::Linker};

use crate::{
    ExecutionLog, PluginHealth, PluginIdentity,
    calls::Calls,
    failure::{self, codes},
    link::link_secrets,
    manifest::{PluginManifest, PluginType, resolve_settings, validate_manifest},
    runtime::{PluginStoreState, SandboxEngine, http_granted, settings_granted},
    viewer::{Ended, bounded, infallible, settle},
};

mod guest;
mod network;
mod validate;

use guest::{SecretsGuest, SecretsIndices};
use network::Network;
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
    /// Loopback ports no plugin reaches whatever its manifest grants or the person entered:
    /// rCommander's MCP port.
    pub refused_ports: Vec<u16>,
    /// The address the person entered and approved for a source with `net_http = { entered =
    /// true }`: every request goes to its scheme, host and port. `None` (not set up, a
    /// conformance run) denies every request. Any other source ignores it.
    pub address: Option<String>,
    /// The values the person stored for the manifest's `secrets` slots, for that address alone.
    pub secrets: Vec<(String, SecretString)>,
    /// The TLS of an HTTPS address: the system roots, then the certificate the person trusted
    /// for its host and port. `None`: the system roots alone.
    pub tls: Option<rustls::ClientConfig>,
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
    network: Network,
    /// `[secrets] checkout = true`: a PAM system, asked to lend rather than to get.
    lends: bool,
    /// Asked `checkout-for` in place of `checkout` (contract 0.9.0).
    for_target: bool,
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
        let for_target = manifest.lends_for_target();
        if lends && !indices.lends(for_target) {
            tracing::debug!("a lending source's component does not export its contract's checkout");
            return Err(invalid());
        }
        let network = Network::new(manifest, &options, sandbox.timeout())?;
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
                network,
                lends,
                for_target,
            }),
        })
    }

    /// Whether the source lends its secret for a session (`[secrets] checkout = true`): the
    /// engine asks [`Self::checkout`] then, never [`Self::get`].
    #[must_use]
    pub fn lends(&self) -> bool {
        self.shared.lends
    }

    /// Whether the source is told the server a secret is for and may lend an account with it:
    /// a lending source of contract 0.9.0 or later (RC-130-11).
    #[must_use]
    pub fn lends_for_target(&self) -> bool {
        self.shared.for_target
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
                let network = &self.shared.network;
                let raw = settle(network.masked(ended), false, &mut false)?;
                validate::entries(raw, limit, network)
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
        self.discreet("get", async {
            let (mut store, guest) = self.enter("get").await?;
            let ended = bounded(
                self.calls().wall_clock(),
                guest.call_get(&mut store, id, validate::field(field)),
            )
            .await;
            let network = &self.shared.network;
            let raw = settle(network.masked(ended), false, &mut false)?;
            validate::secret(raw, network)
        })
        .await
    }

    /// Lends the secret `field` of entry `id` for a session on `target`, with the person's
    /// `reason` when the system asked for one (`rc_plugin_api::secrets::REASON_REQUIRED`).
    ///
    /// Only a source of contract 0.9.0 or later is told the target ([`Self::lends_for_target`]);
    /// an earlier one is asked as before and never learns it. What such a source lends and the
    /// host refuses is given back at once: nobody else knows its id.
    pub async fn checkout(
        &self,
        id: &str,
        field: SecretField,
        reason: Option<&str>,
        target: &LeaseTarget,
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
        let field = validate::field(field);
        let network = &self.shared.network;
        if !self.lends_for_target() {
            return self
                .discreet("checkout", async {
                    let (mut store, guest) = self.enter("checkout").await?;
                    let ended = bounded(
                        self.calls().wall_clock(),
                        guest.call_checkout(&mut store, id, field, reason),
                    )
                    .await;
                    let raw = settle(network.masked(ended), false, &mut false)?;
                    validate::lease(raw, network)
                })
                .await;
        }
        let mut lent = None;
        let answered = self
            .discreet("checkout-for", async {
                let (mut store, guest) = self.enter("checkout-for").await?;
                let ended = bounded(
                    self.calls().wall_clock(),
                    guest.call_checkout_for(&mut store, id, field, reason, target),
                )
                .await;
                let raw = settle(network.masked(ended), false, &mut false)?;
                lent = validate::entry_id(&raw.id).then(|| raw.id.clone());
                validate::grant(raw, network)
            })
            .await;
        if let (Err(_), Some(refused)) = (&answered, &lent) {
            // The refusal is what the caller hears; a failed return is in the execution log.
            let _ = self.checkin(refused).await;
        }
        answered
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
        self.discreet("checkin", async {
            let (mut store, guest) = self.enter("checkin").await?;
            let ended = bounded(
                self.calls().wall_clock(),
                guest.call_checkin(&mut store, lease_id),
            )
            .await;
            settle(self.shared.network.masked(ended), false, &mut false)
        })
        .await
    }

    /// [`Calls::recorded`] for a call that handles a secret (RC-130-11). What the plugin says of its
    /// failure could carry it: its parameters go no further, and a code of its own - the caller
    /// looks it up among the plugin's texts - is not in the record.
    async fn discreet<T>(
        &self,
        operation: &'static str,
        call: impl Future<Output = Result<T, Failure>>,
    ) -> Result<T, Failure> {
        let mut said = None;
        let answered = self
            .calls()
            .recorded(operation, async {
                call.await.map_err(|mut failure| {
                    if !failure.code().is_some_and(host_code) {
                        failure.params.clear();
                        said = failure.code.take();
                    }
                    failure
                })
            })
            .await;
        answered.map_err(|mut failure| {
            failure.code = said.or(failure.code);
            failure
        })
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
        store.data_mut().http = shared.network.grant();
        shared
            .calls
            .sandbox
            .begin_call(&mut store, operation)
            .map_err(failure::host_failed)?;
        if !matches!(operation, "status" | "search") {
            store.data_mut().log_budget.withhold();
        }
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

/// Whether `code` is the host's: a plugin's own has a dot in it (`viewer/convert.rs`).
fn host_code(code: &str) -> bool {
    !code.contains('.')
}

#[cfg(test)]
#[path = "secrets_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "checkout_tests.rs"]
mod checkout_tests;

#[cfg(test)]
#[path = "target_tests.rs"]
mod target_tests;
