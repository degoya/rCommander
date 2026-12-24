//! The access of a secret source at an address only the person knows (RC-130-11): entered,
//! checked, approved and given its values in the window; read when the source is built.
//!
//! A plugin with `net_http = { entered = true }` reaches nothing until a person approved an
//! address for it. The address is HTTPS, or HTTP to this machine, never the port of rCommander's
//! own MCP server; its certificate is judged and asked about as an inventory's is. The values of
//! the plugin's `secrets` slots are sealed in the vault (`rc_db::secret_source_access`), handed
//! to the plugin host alone and remembered for the scrub list; the plugin names them as markers.
//! A changed address, or a package signed by another key, drops the values and the approval.
//!
//! Every command here is `GuiOnly`. `secrets.sources`, a read, says whether an address is
//! entered and approved ([`SourceAccessInfo`]), never which one or what it is opened with.

use rc_db::{
    SOURCE_ACCESS_SECRET_COLUMN, SOURCE_ACCESS_SECRETS_TABLE, SealedAccessValue,
    SecretSourceAccess, SourceAccessError,
};
use rc_plugin_api::secrets::SourceState;
use rc_plugin_host::{InstalledPlugin, PluginManifest, net_http_entered, secret_slots};
use rc_remote::ftp::HttpsTls;
use rc_vault::{ExposeSecret as _, FieldRef, SecretString, VaultState};
use serde::{Deserialize, Serialize};
use url::Url;

use super::{SecretSourceError, SecretSourcesOutcome, commands::answer, refused_ports};
use crate::{Engine, EngineError, Outcome, inventory::InventorySecret};

/// What `secrets.sources` says of a source that needs an address.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceAccessInfo {
    pub has_address: bool,
    pub approved: bool,
}

/// A source's access as the window's form shows it: never a value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceAccess {
    /// `plugin:<id>`.
    pub source: String,
    pub name: String,
    /// The key the plugin is signed with, which goes along with what is saved for it.
    pub plugin_key: String,
    pub address: Option<String>,
    pub approved: bool,
    /// The slots of the plugin's `secrets` grant; a value for each is asked in the form.
    pub slots: Vec<String>,
    /// Those a value is stored for.
    pub stored: Vec<String>,
}

/// The parameters of `secrets.source_access_save`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceAccessRequest {
    pub source: String,
    /// The key the plugin was signed with as the person saw it: another one by now is refused.
    pub plugin_key: String,
    pub address: String,
    /// The person allows the source to reach the address; without it nothing is reached.
    pub approved: bool,
    /// The values given now; a slot left out or empty keeps its own.
    #[serde(default)]
    pub secrets: Vec<InventorySecret>,
}

/// The state MCP reads of a source at an entered address that is set up: whether it answers, only
/// the person's window finds out.
const SOURCE_NOT_ASKED: &str = "not_asked";

/// What a source is built with: the approved address, its values and its TLS.
pub(super) struct ApprovedAccess {
    pub(super) address: String,
    pub(super) secrets: Vec<(String, SecretString)>,
    pub(super) tls: Option<HttpsTls>,
}

/// `address` as it is stored: HTTPS, or HTTP to this machine's loopback; no user or password in
/// it, and never a port in `refused`.
fn checked_address(address: &str, refused: &[u16]) -> Result<String, SecretSourceError> {
    let invalid = |reason| Err(SecretSourceError::AddressInvalid { reason });
    let address = address.trim();
    if address
        .chars()
        .any(|letter| letter.is_control() || letter.is_whitespace())
    {
        return invalid("a space or a control character");
    }
    let Ok(url) = Url::parse(address) else {
        return invalid("not an address such as https://vault.example.net/");
    };
    if !url.username().is_empty() || url.password().is_some() {
        return invalid("a user or a password belongs into its own field");
    }
    let loopback = matches!(
        url.host_str(),
        Some("localhost" | "127.0.0.1" | "[::1]" | "::1")
    );
    match (url.scheme(), url.host_str()) {
        ("https", Some(_)) => {}
        ("http", Some(_)) if loopback => {}
        _ => return invalid("https, or http to this machine, and nothing else"),
    }
    if loopback
        && url
            .port_or_known_default()
            .is_some_and(|port| refused.contains(&port))
    {
        return invalid("rCommander's own MCP server answers there");
    }
    Ok(url.to_string())
}

/// `error` under this module's codes.
fn access_failed(name: &str, error: SourceAccessError) -> EngineError {
    match error {
        SourceAccessError::NotFound => SecretSourceError::NotSetUp {
            name: name.to_owned(),
        }
        .into(),
        SourceAccessError::Db(error) => error.into(),
        _ => SecretSourceError::AddressInvalid {
            reason: "it cannot be stored",
        }
        .into(),
    }
}

/// `access` as the plugin of `manifest` has it: an approval and values given to a package signed
/// by another key are none of its.
fn of_its_signer(mut access: SecretSourceAccess, manifest: &PluginManifest) -> SecretSourceAccess {
    if access.plugin_key != manifest.public_key {
        access.approved = false;
        access.slots.clear();
    }
    access
}

/// `value` as it is stored: without the space around it that a paste brings, which the server
/// never gets to see and its echo would not have; `None` for nothing. A line break or another
/// control character inside fits into no header and is refused.
fn checked_value(value: &SecretString) -> Result<Option<SecretString>, SecretSourceError> {
    let value = value.expose_secret().trim();
    if value.chars().any(char::is_control) {
        return Err(SecretSourceError::AccessValueInvalid);
    }
    Ok((!value.is_empty()).then(|| SecretString::from(value)))
}

pub(super) fn needs_address(manifest: &PluginManifest) -> bool {
    net_http_entered(manifest).unwrap_or(false)
}

impl Engine {
    /// What is stored for the plugin of `manifest`; an approval given to a package signed by
    /// another key counts for nothing.
    async fn stored_access(
        &self,
        manifest: &PluginManifest,
    ) -> Result<Option<SecretSourceAccess>, EngineError> {
        let stored = self
            .db()?
            .secret_source_access(&manifest.id)
            .await
            .map_err(|error| access_failed(&manifest.name, error))?;
        Ok(stored.map(|access| of_its_signer(access, manifest)))
    }

    /// Whether the plugin of `manifest` needs an address, and what is there; `None` for a source
    /// on this machine.
    pub(super) async fn source_access_info(
        &self,
        manifest: &PluginManifest,
    ) -> Result<Option<SourceAccessInfo>, EngineError> {
        if !needs_address(manifest) {
            return Ok(None);
        }
        let stored = self.stored_access(manifest).await?;
        Ok(Some(SourceAccessInfo {
            has_address: stored.is_some(),
            approved: stored.is_some_and(|access| access.approved),
        }))
    }

    /// The state of a source at an entered address as MCP reads it, and the code that goes with
    /// `failed`: from what is stored, nothing is asked.
    pub(super) async fn source_state_unasked(
        &self,
        manifest: &PluginManifest,
    ) -> Result<(String, Option<String>), EngineError> {
        let failed = |error: EngineError| ("failed".to_owned(), Some(error.code().to_owned()));
        let stored = self.stored_access(manifest).await?;
        let Some(access) = stored.filter(|access| access.approved) else {
            let name = manifest.name.clone();
            return Ok(failed(SecretSourceError::NotSetUp { name }.into()));
        };
        let unlocked = matches!(
            self.vault_handle().await?.state(),
            VaultState::Unlocked { .. }
        );
        if !access.slots.is_empty() && !unlocked {
            return Ok(failed(EngineError::VaultLocked));
        }
        Ok((SOURCE_NOT_ASKED.to_owned(), None))
    }

    /// What the plugin of `manifest` is built with; `None` for a source on this machine.
    ///
    /// # Errors
    ///
    /// `secret_source_not_set_up` without an approved address, `vault_locked` when a value is
    /// stored and the vault is locked.
    pub(super) async fn approved_access(
        &self,
        manifest: &PluginManifest,
    ) -> Result<Option<ApprovedAccess>, EngineError> {
        if !needs_address(manifest) {
            return Ok(None);
        }
        // The address, the approval and the values in one read: what is changed meanwhile never
        // sends a new value to the old address.
        let stored = self
            .db()?
            .sealed_secret_source_access(&manifest.id)
            .await
            .map_err(|error| access_failed(&manifest.name, error))?;
        let Some((access, values)) = stored
            .map(|(access, values)| (of_its_signer(access, manifest), values))
            .filter(|(access, _)| access.approved)
        else {
            return Err(SecretSourceError::NotSetUp {
                name: manifest.name.clone(),
            }
            .into());
        };
        let mut secrets = Vec::new();
        let slots = secret_slots(manifest).unwrap_or_default();
        for sealed in values {
            if slots.contains(&sealed.slot) {
                let value = self.access_value(&sealed).await?;
                secrets.push((sealed.slot, value));
            }
        }
        let tls = self.inventory_tls(&access.address).await?;
        Ok(Some(ApprovedAccess {
            address: access.address,
            secrets,
            tls,
        }))
    }

    /// The value `sealed`, decrypted and remembered for the scrub list.
    async fn access_value(&self, sealed: &SealedAccessValue) -> Result<SecretString, EngineError> {
        let row = sealed.id.to_string();
        let field = FieldRef::new(
            SOURCE_ACCESS_SECRETS_TABLE,
            SOURCE_ACCESS_SECRET_COLUMN,
            &row,
        );
        let vault = self.vault_handle().await?;
        let value =
            vault.decrypt_string_for(&field, &sealed.value_enc, crate::secrets::secret_use())?;
        self.remember_secret(&value);
        Ok(value)
    }

    /// The installed source `source`, one that needs an address.
    async fn source_with_address(&self, source: &str) -> Result<InstalledPlugin, EngineError> {
        let package = self.source_package(source).await?;
        if needs_address(&package.manifest) {
            Ok(package)
        } else {
            Err(SecretSourceError::Invalid {
                reason: "the source takes no address",
            }
            .into())
        }
    }

    /// `secrets.source_access`: the address of `source` and which slots hold a value.
    pub(crate) async fn source_access(&self, source: &str) -> Result<Outcome, EngineError> {
        let package = self.source_with_address(source).await?;
        self.access_answer(source, &package.manifest).await
    }

    async fn access_answer(
        &self,
        source: &str,
        manifest: &PluginManifest,
    ) -> Result<Outcome, EngineError> {
        let stored = self.stored_access(manifest).await?;
        let (address, approved, held) = match stored {
            Some(access) => (Some(access.address), access.approved, access.slots),
            None => (None, false, Vec::new()),
        };
        Ok(answer(SecretSourcesOutcome::Access(SourceAccess {
            source: source.to_owned(),
            name: manifest.name.clone(),
            plugin_key: manifest.public_key.clone(),
            address,
            approved,
            slots: secret_slots(manifest).unwrap_or_default(),
            stored: held,
        })))
    }

    /// `secrets.source_access_save`: the address of a source, the person's approval and the
    /// values for its slots, sealed in the vault. What the source lent goes back first, with the
    /// access it was lent under.
    pub(crate) async fn save_source_access(
        &self,
        request: SourceAccessRequest,
    ) -> Result<Outcome, EngineError> {
        let package = self.source_with_address(&request.source).await?;
        let manifest = package.manifest;
        if request.plugin_key != manifest.public_key {
            // Installed since: what the person allows they allow for the plugin they saw.
            return Err(SecretSourceError::OtherKey {
                name: manifest.name,
            }
            .into());
        }
        let address = checked_address(&request.address, &refused_ports())?;
        let slots = secret_slots(&manifest).unwrap_or_default();
        let mut given = Vec::new();
        for secret in &request.secrets {
            if let Some(value) = checked_value(secret.value.secret())? {
                given.push((secret.slot.as_str(), value));
            }
        }
        if given
            .iter()
            .any(|(slot, _)| !slots.iter().any(|known| known == slot))
        {
            return Err(SecretSourceError::Invalid {
                reason: "the source has no such field",
            }
            .into());
        }
        // A locked or missing vault stops it here, before the address changes.
        for (_, value) in &given {
            let trial = FieldRef::new(
                SOURCE_ACCESS_SECRETS_TABLE,
                SOURCE_ACCESS_SECRET_COLUMN,
                "0",
            );
            self.vault_handle().await?.encrypt_str(&trial, value)?;
        }
        let held = self.stored_access(&manifest).await?;
        self.return_leases_of(&request.source).await;
        {
            let _writes = self.inner.secret_writes.lock().await;
            self.db()?
                .save_secret_source_access(
                    &manifest.id,
                    &manifest.public_key,
                    &address,
                    request.approved,
                )
                .await
                .map_err(|error| access_failed(&manifest.name, error))?;
        }
        for (slot, value) in &given {
            self.store_access_secret(&manifest, &address, slot, value)
                .await?;
        }
        // What a login beside this one was still lent under the old access.
        self.return_leases_of(&request.source).await;
        if held.is_some_and(|access| !access.slots.is_empty()) {
            // Another address dropped them; the vault may hold nothing now.
            self.announce_if_vault_unused().await;
        }
        self.access_answer(&request.source, &manifest).await
    }

    /// `value` sealed as `slot` of the source at `address`.
    async fn store_access_secret(
        &self,
        manifest: &PluginManifest,
        address: &str,
        slot: &str,
        value: &SecretString,
    ) -> Result<(), EngineError> {
        let _writes = self.inner.secret_writes.lock().await;
        let vault = self.vault_handle().await?;
        self.db()?
            .store_secret_source_access_secret(&manifest.id, address, slot, |row| {
                let field = FieldRef::new(
                    SOURCE_ACCESS_SECRETS_TABLE,
                    SOURCE_ACCESS_SECRET_COLUMN,
                    row,
                );
                vault.encrypt_str(&field, value)
            })
            .await
            .map_err(|error| self.secret_write_failed(access_failed(&manifest.name, error)))??;
        self.remember_secret(value);
        tracing::debug!(plugin = %manifest.id, slot, "a secret source's access stored");
        Ok(())
    }

    /// `secrets.source_access_delete`: the address and its values go; what the source lent goes
    /// back first.
    pub(crate) async fn delete_source_access(&self, source: &str) -> Result<Outcome, EngineError> {
        let package = self.source_with_address(source).await?;
        self.return_leases_of(source).await;
        {
            let _writes = self.inner.secret_writes.lock().await;
            self.db()?
                .delete_secret_source_access(&package.manifest.id)
                .await
                .map_err(|error| access_failed(&package.manifest.name, error))?;
        }
        self.announce_if_vault_unused().await;
        self.access_answer(source, &package.manifest).await
    }

    /// `secrets.source_test`: whether the source answers at its address with its access. A
    /// certificate nobody trusts yet becomes the person's question.
    pub(crate) async fn test_source(&self, source: &str) -> Result<Outcome, EngineError> {
        let loaded = self.load_source(source).await?;
        let state = match loaded.status().await {
            Ok(state) => state,
            Err(failure) => return Err(self.source_failed(&loaded, &failure, true).await),
        };
        if state != SourceState::Ready
            && let Some(refused) = self.source_certificate_refused(&loaded, true).await
        {
            return Err(refused);
        }
        Ok(answer(SecretSourcesOutcome::Tested {
            source: source.to_owned(),
            state: state.as_str().to_owned(),
        }))
    }
}

#[cfg(test)]
#[path = "access_tests.rs"]
mod tests;
