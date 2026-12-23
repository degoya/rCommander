//! What a connection's tree is built with (`plugins/filesystem/store.rs`): the address, the form's
//! fields, the values of its slots and the TLS of its server. Only the plugin host gets it; the
//! plugin itself reads the fields and never a secret.

use rc_db::{
    PLUGIN_CONNECTION_SECRET_COLUMN, PLUGIN_CONNECTION_SECRETS_TABLE, PluginConnection, SealedSlot,
};
use rc_plugin_host::{ConnectionOptions, PluginManifest, secret_slots};
use rc_remote::ftp::HttpsTls;
use rc_vault::{FieldRef, SecretString, VaultError};

use super::PluginConnectionsError;
use crate::{Engine, EngineError, secret_sources::refused_ports};

/// What [`Engine::plugin_connection_access`] puts together.
pub(crate) struct Connected {
    pub(crate) options: ConnectionOptions,
    /// The TLS of an HTTPS address, which knows the certificate it refused.
    pub(crate) tls: Option<HttpsTls>,
    /// The loopback ports the address was held against.
    pub(crate) refused: Vec<u16>,
}

/// Whether both reach the same with the same: another name or folder changes nothing of it.
pub(crate) fn same_reach(one: &PluginConnection, other: &PluginConnection) -> bool {
    let reach = |connection: &PluginConnection| PluginConnection {
        name: String::new(),
        folder_id: None,
        ..connection.clone()
    };
    reach(one) == reach(other)
}

impl Engine {
    /// The access of `connection` for the plugin of `manifest`. The desk plants a tree only for a
    /// connection that is approved and whose key is the package's; nothing is read for another.
    ///
    /// # Errors
    ///
    /// `plugin_connection_changed` when another window saved it otherwise since, `vault_locked` and
    /// what else keeps a secret away, a database failure.
    pub(crate) async fn plugin_connection_access(
        &self,
        connection: &PluginConnection,
        manifest: &PluginManifest,
    ) -> Result<Connected, EngineError> {
        // Read as one: a value entered since is for the address it was entered with.
        let stored = self.db()?.plugin_connection_sealed(connection.id).await?;
        let (now, sealed) = stored;
        if !same_reach(&now, connection) {
            return Err(PluginConnectionsError::Changed.into());
        }
        let slots = secret_slots(manifest).unwrap_or_default();
        let mut secrets = Vec::new();
        for sealed in sealed.iter().filter(|sealed| slots.contains(&sealed.slot)) {
            let value = self.plugin_connection_value(sealed).await?;
            secrets.push((sealed.slot.clone(), value));
        }
        // The trust an inventory's address has too: the system roots, then what a person trusted.
        let tls = self.inventory_tls(&connection.address).await?;
        let refused = refused_ports();
        Ok(Connected {
            options: ConnectionOptions {
                address: Some(connection.address.clone()),
                fields: connection.fields.clone().into_iter().collect(),
                secrets,
                refused_ports: refused.clone(),
                tls: tls.as_ref().map(HttpsTls::client_config),
            },
            tls,
            refused,
        })
    }

    /// `sealed` decrypted.
    async fn plugin_connection_value(
        &self,
        sealed: &SealedSlot,
    ) -> Result<SecretString, EngineError> {
        let row = sealed.row.to_string();
        let field = FieldRef::new(
            PLUGIN_CONNECTION_SECRETS_TABLE,
            PLUGIN_CONNECTION_SECRET_COLUMN,
            &row,
        );
        let by = crate::secrets::secret_use();
        match self
            .vault_handle()
            .await?
            .decrypt_string_for(&field, &sealed.value, by)
        {
            Ok(value) => {
                self.remember_secret(&value);
                Ok(value)
            }
            Err(VaultError::Locked) => Err(EngineError::VaultLocked),
            Err(error) => Err(error.into()),
        }
    }
}
