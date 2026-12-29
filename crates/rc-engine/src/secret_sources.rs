//! Secrets a connection takes from a source instead of the vault (RC-100-34).
//!
//! A reference (`rc_db::SecretSourceRef`, migration 0017) names the source - an installed,
//! enabled secrets plugin as `plugin:<id>` (RC-100-33), or `wincred`, the Windows credential
//! manager built into the core (RC-100-37, `secret_sources/wincred.rs`) - and the entry in it.
//! [`Engine::resolve_secret`] asks the reference first, the vault only when there is none.
//!
//! The source is asked at every connect: nothing is cached, the plugin is built for the call
//! (its compiled component comes from the compile cache) and dropped after it. The value goes on
//! the scrub list ([`Engine::remember_secret`]) and lives as a `SecretString` until the login has
//! it. When `get` fails the source is asked for its `status`, so the person reads why: locked
//! (unlock it in the manager - rCommander never asks for its master password), unreachable,
//! unlicensed, or the plugin's own failure code. The host bounds every call (RC-100-33), so a
//! source that hangs fails the connect instead of holding it.
//!
//! The commands are in `secret_sources/commands.rs`: listing the sources and searching one are
//! reads (titles, users and addresses, never a value); setting or removing a reference is the
//! window's alone (`GuiOnly`).
//!
//! A PAM system lends its secret instead (`[secrets] checkout = true`, RC-100-38): checked out at
//! connect, held for the session and given back when it ends (`secret_sources/leases.rs`).
//!
//! Such a system often answers on an address only the person knows: it is entered, approved and
//! given its access in the window (`secret_sources/access.rs`, RC-130-11), told the server the
//! secret is for, and may lend an account with it (`secret_sources/account.rs`).
//!
//! A one-time code comes from a password manager the same way (kind `totp_seed`, the plugin
//! field `totp`, RC-060-08): the manager makes the current code, its seed never reaches
//! rCommander ([`Engine::code_from_source`]). The licence is the plugin's own check (RC-100-36):
//! without one its `status` is `unlicensed` and the code is refused as every secret it holds.

mod access;
mod account;
mod checkout;
mod commands;
mod error;
mod leases;
mod loaded;
mod returns;
mod said;
pub(crate) mod wincred;

use std::{
    path::Path,
    sync::atomic::{AtomicU16, Ordering},
};

use rc_plugin_api::secrets::SourceState;
use rc_plugin_host::{
    InstalledPlugin, PluginType, SecretsOptions, SecretsPlugin, codes, installed,
};
use rc_plugin_types::{Failure, FailureKind};
use rc_remote::ftp::HttpsTls;
use rc_vault::{ExposeSecret as _, SecretString};

pub use access::{SourceAccess, SourceAccessInfo, SourceAccessRequest};
pub(crate) use account::{LentLogin, LentSecret};
pub use checkout::{CHECKOUT_KEEP_REASON_KEY, MAX_CHECKOUT_REASON_CHARS};
pub(crate) use commands::check_reference;
pub use commands::{SecretSourceInfo, SecretSourcesOutcome, SourceEntry};
pub use error::SecretSourceError;
pub(crate) use leases::{LeaseClaim, Leases};
pub(crate) use loaded::LoadedSource;
use loaded::{Backend, Network};
pub use rc_db::SecretSourceRef;
pub use wincred::WINCRED_SOURCE_KEY;

use crate::recover::LogPanic as _;
use crate::{
    Engine, EngineError, EngineEvent, SecretRef, plugin_admin::PluginBase, plugins::PluginSettings,
};

/// The prefix of a plugin source's name; the plugin's id follows.
pub const PLUGIN_SOURCE_PREFIX: &str = "plugin:";

/// The Windows credential manager's source name (RC-100-37).
pub const WINCRED_SOURCE: &str = "wincred";

/// The loopback port rCommander's MCP server listens on in this process; no secret source reaches
/// it, whatever its manifest grants. 0 while no server runs.
static MCP_PORT: AtomicU16 = AtomicU16::new(0);

/// Notes the port the MCP server bound, so no secret source's `http` reaches it.
pub fn note_mcp_port(port: u16) {
    MCP_PORT.store(port, Ordering::Relaxed);
}

/// The loopback ports no plugin reaches: the MCP server's, while one runs. An inventory's
/// entered address is held to it too (RC-100-39).
pub(crate) fn refused_ports() -> Vec<u16> {
    match MCP_PORT.load(Ordering::Relaxed) {
        0 => Vec::new(),
        port => vec![port],
    }
}

/// Whether `text` is a one-time code as a manager makes it: 4 to 10 ASCII letters or digits
/// (six digits as a rule; Steam's five letters and digits).
fn is_code(text: &str) -> bool {
    (4..=10).contains(&text.len()) && text.bytes().all(|byte| byte.is_ascii_alphanumeric())
}

impl Engine {
    /// The value of the secret `reference` points to, asked from its source now - or lent by it:
    /// the lease held for the connection while it stands, else a new checkout (`leases.rs`),
    /// used by `claim`. `announce` lets a PAM system's wish for a reason open the window's
    /// question.
    pub(crate) async fn secret_from_source(
        &self,
        reference: &SecretSourceRef,
        announce: bool,
        claim: &LeaseClaim,
    ) -> Result<SecretString, EngineError> {
        self.account_from_source(reference, announce, claim)
            .await
            .map(|lent| lent.value)
    }

    /// [`Engine::secret_from_source`] with the account the source lent, if it lent one.
    pub(crate) async fn account_from_source(
        &self,
        reference: &SecretSourceRef,
        announce: bool,
        claim: &LeaseClaim,
    ) -> Result<LentSecret, EngineError> {
        let target = self.lease_target(reference.connection_id).await?;
        let secret = SecretRef {
            connection: reference.connection_id,
            kind: reference.kind,
        };
        let book = &self.inner.remotes.leases;
        let turn = book.checkouts.take(reference.connection_id).await;
        match book.find(reference, &target, leases::unix_now(), claim.claimant()) {
            leases::Found::Value(lent, by) => {
                claim.note(secret, by);
                return Ok(lent);
            }
            leases::Found::Stale(ended) => self.give_back(ended).await,
            leases::Found::Nothing => {}
        }
        let source = match self.load_source(&reference.source).await {
            // The access to the source lies in the vault, as any stored secret does.
            Err(EngineError::VaultLocked) => {
                if announce && !crate::read_guard::from_mcp() {
                    self.publish(EngineEvent::SecretNeeded { secret });
                }
                return Err(EngineError::VaultLocked);
            }
            loaded => loaded?,
        };
        if source.lends() {
            // What it would not take back before may stand in the way of the next one.
            self.settle_owed(Some(&reference.source)).await;
            let checkout = self.checkout_secret(reference, source, target, announce, claim, turn);
            return Box::pin(checkout).await;
        }
        drop(turn);
        let value = Box::pin(self.ask_source(source, reference, announce)).await?;
        Ok(LentSecret { value, user: None })
    }

    /// The current one-time code of the entry `reference` (kind `totp_seed`) points to, made by
    /// the password manager (field `totp`, RC-060-08): the seed stays there. Asked with `get` when
    /// the server wants the code - never checked out or held, a code lives for seconds. A source
    /// without a licence answers `unlicensed` (RC-100-36), as for every secret it holds.
    ///
    /// # Errors
    ///
    /// What [`Engine::secret_from_source`] fails with; an answer that is no code
    /// ([`codes::PLUGIN_BAD_OUTPUT`]).
    pub(crate) async fn code_from_source(
        &self,
        reference: &SecretSourceRef,
        announce: bool,
    ) -> Result<SecretString, EngineError> {
        let source = self.load_source(&reference.source).await?;
        let name = source.name.clone();
        let value = Box::pin(self.ask_source(source, reference, announce)).await?;
        let code = value.expose_secret().trim();
        if !is_code(code) {
            tracing::debug!(
                connection = %reference.connection_id,
                "a secret source answered no one-time code"
            );
            return Err(SecretSourceError::Failed {
                name,
                code: codes::PLUGIN_BAD_OUTPUT.to_owned(),
                words: None,
            }
            .into());
        }
        let code = SecretString::from(code.to_owned());
        self.remember_secret(&code);
        Ok(code)
    }

    /// The secret `reference` points to, asked from `source` with `get` and remembered for the
    /// scrub list; a failure says why by the source's state.
    async fn ask_source(
        &self,
        source: LoadedSource,
        reference: &SecretSourceRef,
        announce: bool,
    ) -> Result<SecretString, EngineError> {
        match source.get(&reference.entry_id, reference.kind).await {
            Ok(value) => {
                self.remember_secret(&value);
                Ok(value)
            }
            Err(failure) => {
                tracing::debug!(
                    connection = %reference.connection_id,
                    kind = reference.kind.as_str(),
                    "a secret source did not hand out the secret"
                );
                Err(self.source_failed(&source, &failure, announce).await)
            }
        }
    }

    /// Why a call to `source` failed: a certificate the trust refused, which becomes the
    /// person's question as for FTPS (`announce`), or by the state the source answers now.
    async fn source_failed(
        &self,
        source: &LoadedSource,
        failure: &Failure,
        announce: bool,
    ) -> EngineError {
        if let Some(refused) = self.source_certificate_refused(source, announce).await {
            return refused;
        }
        let state = source.status().await.ok();
        let name = source.name.clone();
        let mut error =
            SecretSourceError::from_state(name, state, failure.kind, "plugin_failed".to_owned());
        if let SecretSourceError::Failed { words, code, .. } = &mut error {
            *words = self.source_words(source, failure).await;
            *code = said::told_code(failure, words.as_deref());
        }
        error.into()
    }

    /// What a call to `source` fails with when its server's certificate was refused: never the
    /// server's name, and a question for the person's own call only (`announce`).
    async fn source_certificate_refused(
        &self,
        source: &LoadedSource,
        announce: bool,
    ) -> Option<EngineError> {
        let tls = source.network.as_ref()?.tls.as_ref()?;
        let rejection = tls.rejection()?;
        let ask = announce && !crate::read_guard::from_mcp();
        Some(
            self.source_certificate_error(source.name.clone(), rejection, ask)
                .await,
        )
    }

    /// The installed, enabled secrets plugins, each with its manifest; none while
    /// `plugins.enabled` is off or before the engine knows its plugins.
    pub(crate) async fn installed_sources(&self) -> Vec<InstalledPlugin> {
        self.installed_of(PluginType::Secrets).await
    }

    /// The installed, enabled plugins of `kind` (a secret source, an inventory - RC-100-39),
    /// each with its manifest; none while `plugins.enabled` is off or before the engine knows
    /// its plugins.
    pub(crate) async fn installed_of(&self, kind: PluginType) -> Vec<InstalledPlugin> {
        if !PluginSettings::read(self.db().ok()).await.enabled {
            return Vec::new();
        }
        let mut installed = self.installed_plugins().await;
        installed.retain(|package| package.enabled && package.manifest.plugin_type == kind);
        installed
    }

    /// Every installed plugin with its manifest; `enabled` is off for all of them while
    /// `plugins.enabled` is. None before the engine knows its plugins.
    pub(crate) async fn installed_plugins(&self) -> Vec<InstalledPlugin> {
        let settings = PluginSettings::read(self.db().ok()).await;
        let Some(data_dir) = self.plugins_data_dir().map(Path::to_path_buf) else {
            return Vec::new();
        };
        match tokio::task::spawn_blocking(move || installed::list(&data_dir))
            .await
            .log_panic("engine.secret_source_list")
        {
            Ok(Ok(packages)) => packages
                .into_iter()
                .map(|mut package| {
                    package.enabled &= settings.enabled;
                    package
                })
                .collect(),
            Ok(Err(error)) => {
                tracing::warn!(error = %format!("{error:#}"), "the installed plugins could not be listed");
                Vec::new()
            }
            Err(error) => {
                tracing::warn!(%error, "the installed plugins could not be listed");
                Vec::new()
            }
        }
    }

    /// Whether the Windows credential manager is offered: on Windows, while
    /// `vault.wincred_source` is on.
    pub(crate) async fn wincred_offered(&self) -> bool {
        wincred::PLATFORM && self.setting_on(WINCRED_SOURCE_KEY).await
    }

    /// The Windows credential manager as a loaded source.
    pub(crate) fn wincred_source() -> LoadedSource {
        LoadedSource {
            name: wincred::NAME.to_owned(),
            backend: Backend::Wincred,
            network: None,
            locales: None,
        }
    }

    /// The source named `source`, built for one call.
    pub(crate) async fn load_source(&self, source: &str) -> Result<LoadedSource, EngineError> {
        let missing = || SecretSourceError::Missing {
            name: source.to_owned(),
        };
        if source == WINCRED_SOURCE {
            return if self.wincred_offered().await {
                Ok(Self::wincred_source())
            } else {
                Err(missing().into())
            };
        }
        let package = self.source_package(source).await?;
        self.build_source(package).await
    }

    /// The installed, enabled plugin `source` names (`plugin:<id>`).
    async fn source_package(&self, source: &str) -> Result<InstalledPlugin, EngineError> {
        let id = source.strip_prefix(PLUGIN_SOURCE_PREFIX);
        self.installed_sources()
            .await
            .into_iter()
            .find(|package| Some(package.manifest.id.as_str()) == id)
            .ok_or_else(|| {
                SecretSourceError::Missing {
                    name: source.to_owned(),
                }
                .into()
            })
    }

    /// `package` compiled as a secret source, with the engine's log, its health and settings; one
    /// at an entered address with that address, its TLS and its access.
    pub(crate) async fn build_source(
        &self,
        package: InstalledPlugin,
    ) -> Result<LoadedSource, EngineError> {
        let PluginBase {
            log,
            health,
            settings,
        } = self.plugin_base_options(&package.manifest).await;
        let access = self.approved_access(&package.manifest).await?;
        let mut options = SecretsOptions {
            log,
            health,
            settings,
            refused_ports: refused_ports(),
            ..SecretsOptions::default()
        };
        let mut network = None;
        if let Some(access) = access {
            options.address = Some(access.address);
            options.secrets = access.secrets;
            options.tls = access.tls.as_ref().map(HttpsTls::client_config);
            network = Some(Network { tls: access.tls });
        }
        let name = package.manifest.name.clone();
        let locales = Some(package.version_dir.join("locales"));
        let built = tokio::task::spawn_blocking(move || {
            SecretsPlugin::new(&package.manifest, &package.component, options)
        })
        .await
        .log_panic("engine.secret_source_build");
        match built {
            Ok(Ok(plugin)) => Ok(LoadedSource {
                name,
                backend: Backend::Plugin(plugin),
                network,
                locales,
            }),
            Ok(Err(failure)) => Err(SecretSourceError::Failed {
                name,
                code: failure.code().unwrap_or("plugin_failed").to_owned(),
                words: None,
            }
            .into()),
            Err(error) => {
                tracing::warn!(%error, "a secret source could not be built");
                Err(SecretSourceError::Failed {
                    name,
                    code: "plugin_failed".to_owned(),
                    words: None,
                }
                .into())
            }
        }
    }
}

impl SecretSourceError {
    /// Why a call to the source `name` failed with `kind` and `code`, by the `state` its
    /// `status` answered afterwards: a source that says it is ready lacks the entry, or failed by
    /// itself.
    fn from_state(
        name: String,
        state: Option<SourceState>,
        kind: FailureKind,
        code: String,
    ) -> Self {
        match state {
            Some(SourceState::Locked) => Self::Locked { name },
            Some(SourceState::Unreachable) => Self::Unreachable { name },
            Some(SourceState::Unlicensed) => Self::Unlicensed { name },
            Some(SourceState::Ready) | None if kind == FailureKind::NotFound => {
                Self::EntryMissing { name }
            }
            Some(SourceState::Ready) | None => Self::Failed {
                name,
                code,
                words: None,
            },
        }
    }
}

impl From<SecretSourceError> for EngineError {
    fn from(error: SecretSourceError) -> Self {
        Self::SecretSource(error)
    }
}

#[cfg(test)]
#[path = "secret_sources_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "secret_sources_wincred_tests.rs"]
mod wincred_seam_tests;

#[cfg(test)]
#[path = "secret_sources_lease_tests.rs"]
mod lease_tests;

#[cfg(test)]
#[path = "secret_sources_test_setup.rs"]
mod test_setup;

#[cfg(test)]
#[path = "secret_sources_claim_tests.rs"]
mod claim_tests;

#[cfg(test)]
#[path = "secret_sources_return_tests.rs"]
mod return_tests;

#[cfg(test)]
#[path = "secret_sources_version_tests.rs"]
mod version_tests;

#[cfg(test)]
#[path = "secret_sources_access_tests.rs"]
mod access_tests;

#[cfg(test)]
#[path = "secret_sources_account_tests.rs"]
mod account_tests;

#[cfg(test)]
#[path = "secret_sources_said_tests.rs"]
mod said_tests;

#[cfg(test)]
#[path = "secret_sources_certificate_tests.rs"]
mod certificate_tests;

#[cfg(test)]
#[path = "secret_sources_totp_tests.rs"]
mod totp_tests;
