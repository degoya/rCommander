//! The `plugin_connections.*` commands.

use std::path::Path;

use rc_db::{
    PLUGIN_CONNECTION_SECRET_COLUMN, PLUGIN_CONNECTION_SECRETS_TABLE, PluginConnection,
    PluginConnectionDraft, PluginConnectionError, PluginConnectionId,
};
use rc_plugin_host::{InstalledPlugin, PluginType, secret_slots};
use rc_vault::{FieldRef, SecretString};

use super::{
    PluginConnectionForm, PluginConnectionInfo, PluginConnectionRequest, PluginConnectionsError,
    PluginConnectionsOutcome,
    form::{checked_address, checked_fields, plugin_info, unready},
};
use crate::{
    Engine, EngineError, Outcome, compare::structure::plugin_codes, inventory::InventorySecret,
    plugins::PLUGIN_KEY_CHANGED, read_guard::from_mcp, remote::location,
    secret_sources::refused_ports,
};

fn answer(outcome: PluginConnectionsOutcome) -> Outcome {
    Outcome::PluginConnections(Box::new(outcome))
}

/// `connection` as it is shown; its form unless `quiet`.
fn info(
    connection: PluginConnection,
    installed: &[InstalledPlugin],
    quiet: bool,
) -> PluginConnectionInfo {
    let package = installed
        .iter()
        .find(|package| package.manifest.id == connection.plugin_id);
    let reason = unready(&connection, package);
    // What was approved and stored was so for the other key.
    let other_key = reason == Some(PLUGIN_KEY_CHANGED);
    let scheme = package
        .and_then(|package| package.manifest.filesystem.as_ref())
        .map_or(connection.plugin_id.as_str(), |tree| tree.scheme.as_str());
    PluginConnectionInfo {
        id: connection.id,
        folder: connection.folder_id,
        plugin_name: package.map_or_else(
            || connection.plugin_id.clone(),
            |package| package.manifest.name.clone(),
        ),
        location: location(
            &format!("{scheme}://"),
            &connection.id.to_string(),
            Path::new("/"),
        ),
        ready: reason.is_none(),
        reason: reason.map(str::to_owned),
        name: connection.name,
        plugin: connection.plugin_id,
        form: (!quiet).then(|| PluginConnectionForm {
            plugin_key: connection.plugin_key,
            address: connection.address,
            fields: connection.fields,
            approved: connection.approved && !other_key,
            stored: if other_key {
                Vec::new()
            } else {
                connection.slots
            },
        }),
    }
}

impl Engine {
    /// The installed connection plugins, those switched off included.
    async fn connection_plugins(&self) -> Vec<InstalledPlugin> {
        let mut installed = self.installed_plugins().await;
        installed.retain(|package| package.manifest.plugin_type == PluginType::Connection);
        installed
    }

    /// `plugin_connections.list`: every connection, and the plugins one can be made with. MCP gets
    /// neither a form nor what one asks for.
    pub(crate) async fn list_plugin_connections(&self) -> Result<Outcome, EngineError> {
        let stored = self.db()?.plugin_connections().await?;
        let installed = self.connection_plugins().await;
        let quiet = from_mcp();
        let language = self.fields_language().await;
        let mut plugins = Vec::new();
        for package in installed.iter().filter(|package| package.enabled) {
            let texts = plugin_codes(&package.version_dir.join("locales"), &language).await;
            plugins.extend(plugin_info(package, &texts).map(|mut plugin| {
                if quiet {
                    plugin.key.clear();
                    plugin.fields.clear();
                    plugin.slots.clear();
                }
                plugin
            }));
        }
        Ok(answer(PluginConnectionsOutcome::Listed {
            connections: stored
                .into_iter()
                .map(|connection| info(connection, &installed, quiet))
                .collect(),
            plugins,
        }))
    }

    /// `plugin_connections.save`: a connection added or changed, and the values given for its slots
    /// sealed in the vault. A locked or missing vault stops it before anything is written.
    pub(crate) async fn save_plugin_connection(
        &self,
        request: PluginConnectionRequest,
    ) -> Result<Outcome, EngineError> {
        let db = self.db()?;
        let installed = self.connection_plugins().await;
        let manifest = match installed
            .iter()
            .find(|package| package.manifest.id == request.plugin)
        {
            Some(package) if package.enabled => &package.manifest,
            Some(package) => {
                return Err(PluginConnectionsError::PluginDisabled {
                    plugin: package.manifest.name.clone(),
                }
                .into());
            }
            None => {
                return Err(PluginConnectionsError::PluginMissing {
                    plugin: request.plugin,
                }
                .into());
            }
        };
        if request.plugin_key != manifest.public_key {
            // Installed since: what the person approves they approve for the plugin they saw.
            return Err(PluginConnectionsError::OtherKey {
                plugin: manifest.name.clone(),
            }
            .into());
        }
        let draft = PluginConnectionDraft {
            folder_id: request.folder,
            name: request.name,
            plugin_id: manifest.id.clone(),
            plugin_key: manifest.public_key.clone(),
            address: checked_address(&request.address, &refused_ports())?,
            fields: checked_fields(manifest, &request.fields)?,
            approved: request.approve,
        };
        let slots = secret_slots(manifest).unwrap_or_default();
        let given: Vec<&InventorySecret> = request
            .secrets
            .iter()
            .filter(|secret| !secret.value.is_empty())
            .collect();
        if given.iter().any(|secret| !slots.contains(&secret.slot))
            || request.clear.iter().any(|slot| !slots.contains(slot))
        {
            return Err(PluginConnectionError::SlotInvalid.into());
        }
        for secret in &given {
            let trial = FieldRef::new(
                PLUGIN_CONNECTION_SECRETS_TABLE,
                PLUGIN_CONNECTION_SECRET_COLUMN,
                "0",
            );
            self.vault_handle()
                .await?
                .encrypt_str(&trial, secret.value.secret())?;
        }
        let before = match request.id {
            Some(id) => Some(db.plugin_connection(id).await?),
            None => None,
        };
        // Another name or folder alone ends no transfer.
        let reached = !given.is_empty()
            || !request.clear.is_empty()
            || before.as_ref().is_some_and(|before| {
                before.address != draft.address
                    || before.fields != draft.fields
                    || before.approved != draft.approved
                    || before.plugin_key != draft.plugin_key
            });
        let id = {
            let _writes = self.inner.secret_writes.lock().await;
            match request.id {
                Some(id) => {
                    db.update_plugin_connection(id, &draft).await?;
                    for slot in &request.clear {
                        db.delete_plugin_connection_secret(id, slot).await?;
                    }
                    id
                }
                None => db.create_plugin_connection(&draft).await?,
            }
        };
        let mut stored = Ok(());
        for secret in given {
            let value = secret.value.secret();
            stored = self
                .store_plugin_secret(id, &draft.address, &secret.slot, value)
                .await;
            if stored.is_err() {
                break;
            }
        }
        if stored.is_err() && request.id.is_none() {
            // Half a new connection is none; the failure that is told is the first one.
            if let Err(error) = db.delete_plugin_connection(id).await {
                tracing::warn!(
                    code = error.code(),
                    "a plugin connection stays without its secrets"
                );
            }
        }
        self.plugin_connection_changed(id, reached);
        stored?;
        if before.is_some_and(|before| !before.slots.is_empty()) {
            // Another address or `clear` dropped values; the vault may hold nothing now.
            self.announce_if_vault_unused().await;
        }
        Ok(answer(PluginConnectionsOutcome::Saved { connection: id }))
    }

    /// `plugin_connections.delete`: the connection and its values go, its tree ends and its panels
    /// go home.
    pub(crate) async fn delete_plugin_connection(
        &self,
        id: PluginConnectionId,
    ) -> Result<Outcome, EngineError> {
        {
            let _writes = self.inner.secret_writes.lock().await;
            self.db()?.delete_plugin_connection(id).await?;
        }
        self.plugin_connection_changed(id, true);
        self.announce_if_vault_unused().await;
        Ok(answer(PluginConnectionsOutcome::Deleted { connection: id }))
    }

    /// `value` sealed as `slot` of connection `id` at `address`.
    async fn store_plugin_secret(
        &self,
        id: PluginConnectionId,
        address: &str,
        slot: &str,
        value: &SecretString,
    ) -> Result<(), EngineError> {
        let _writes = self.inner.secret_writes.lock().await;
        let vault = self.vault_handle().await?;
        self.db()?
            .store_plugin_connection_secret(id, address, slot, |row| {
                let field = FieldRef::new(
                    PLUGIN_CONNECTION_SECRETS_TABLE,
                    PLUGIN_CONNECTION_SECRET_COLUMN,
                    row,
                );
                vault.encrypt_str(&field, value)
            })
            .await
            .map_err(|error| self.secret_write_failed(error.into()))??;
        self.remember_secret(value);
        tracing::debug!(connection = %id, slot, "a plugin connection's secret stored");
        Ok(())
    }
}
