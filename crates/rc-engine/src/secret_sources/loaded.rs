//! A source built for one call: a plugin or the Windows credential manager, asked the same way.

use std::{path::PathBuf, pin::Pin};

use rc_plugin_api::secrets::{LeaseTarget, SecretEntry, SecretField, SourceState};
use rc_plugin_host::{Lease, SecretsPlugin};
use rc_plugin_types::{Failure, FailureKind};
use rc_remote::ftp::HttpsTls;
use rc_vault::SecretString;

use super::wincred;
use crate::{SecretKind, recover::LogPanic as _};

/// The plugin field a secret of `kind` is read from.
fn field(kind: SecretKind) -> SecretField {
    match kind {
        SecretKind::Password => SecretField::Password,
        SecretKind::Key => SecretField::PrivateKey,
        SecretKind::Passphrase => SecretField::Passphrase,
        // The current one-time code, made by the manager: its seed never reaches rCommander
        // (RC-060-08, `Engine::code_from_source`).
        SecretKind::TotpSeed => SecretField::Totp,
    }
}

/// A source built for one call, with the name the person knows it by.
pub(crate) struct LoadedSource {
    pub(crate) name: String,
    pub(super) backend: Backend,
    /// What the source reaches over the network; `None` for one on this machine.
    pub(super) network: Option<Network>,
    /// Where the plugin's texts lie; `None` for the credential manager.
    pub(super) locales: Option<PathBuf>,
}

/// The network side of a source at an address the person entered.
pub(super) struct Network {
    /// The TLS of an HTTPS address: it says which certificate a call was refused for.
    pub(super) tls: Option<HttpsTls>,
}

/// What answers for a source: a plugin, or the Windows credential manager.
pub(super) enum Backend {
    Plugin(SecretsPlugin),
    Wincred,
}

// The plugin's futures are boxed: inline they push the layout of the engine's dispatch future
// past the compiler's query depth (`rc-mcp`).
impl LoadedSource {
    /// Whether the source can hand out secrets now; the credential manager always can.
    pub(crate) async fn status(&self) -> Result<SourceState, Failure> {
        match &self.backend {
            Backend::Plugin(plugin) => erased(plugin.status()).await,
            Backend::Wincred => Ok(SourceState::Ready),
        }
    }

    /// At most `limit` entries matching `query`.
    pub(crate) async fn search(
        &self,
        query: &str,
        limit: u32,
    ) -> Result<Vec<SecretEntry>, Failure> {
        match &self.backend {
            Backend::Plugin(plugin) => erased(plugin.search(query, limit)).await,
            Backend::Wincred => {
                let query = query.to_owned();
                blocking(move || wincred::search(&query, limit)).await
            }
        }
    }

    /// The secret `kind` of entry `id`. A credential holds one secret: every kind reads it.
    pub(super) async fn get(&self, id: &str, kind: SecretKind) -> Result<SecretString, Failure> {
        match &self.backend {
            Backend::Plugin(plugin) => erased(plugin.get(id, field(kind))).await,
            Backend::Wincred => {
                let id = id.to_owned();
                blocking(move || wincred::get(&id)).await
            }
        }
    }

    /// Whether the source is a PAM system that lends its secret (RC-100-38).
    pub(crate) fn lends(&self) -> bool {
        matches!(&self.backend, Backend::Plugin(plugin) if plugin.lends())
    }

    /// Whether such a source is told the server a secret is for (RC-130-11).
    pub(super) fn lends_for_target(&self) -> bool {
        matches!(&self.backend, Backend::Plugin(plugin) if plugin.lends_for_target())
    }

    /// Lends the secret `kind` of entry `id` for `target`, with the person's `reason`; a source
    /// of an earlier contract is not told the target.
    pub(super) async fn checkout(
        &self,
        id: &str,
        kind: SecretKind,
        reason: Option<&str>,
        target: &LeaseTarget,
    ) -> Result<Lease, Failure> {
        match &self.backend {
            Backend::Plugin(plugin) => {
                erased(plugin.checkout(id, field(kind), reason, target)).await
            }
            Backend::Wincred => Err(Failure::new(FailureKind::NotSupported)),
        }
    }

    /// Gives the lease `lease_id` back.
    pub(super) async fn checkin(&self, lease_id: &str) -> Result<(), Failure> {
        match &self.backend {
            Backend::Plugin(plugin) => erased(plugin.checkin(lease_id)).await,
            Backend::Wincred => Err(Failure::new(FailureKind::NotSupported)),
        }
    }
}

/// `call` without its type: what holds a call into a plugin is a future of every login, copy and
/// tool, and the compiler would look through all of the sandbox for each.
fn erased<'a, T>(
    call: impl Future<Output = T> + Send + 'a,
) -> Pin<Box<dyn Future<Output = T> + Send + 'a>> {
    Box::pin(call)
}

/// `call` on the blocking pool: the credential functions are system calls.
async fn blocking<T: Send + 'static>(
    call: impl FnOnce() -> Result<T, Failure> + Send + 'static,
) -> Result<T, Failure> {
    tokio::task::spawn_blocking(call)
        .await
        .log_panic("engine.secret_source_call")
        .unwrap_or_else(|_| Err(Failure::new(FailureKind::Other)))
}
