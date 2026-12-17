//! The connection's password for what runs after the login (RC-120-76): the login script's
//! `sudo`, on a connection that logs in with a key or the agent as much as on one that logs in
//! with the password itself.
//!
//! On a key or agent connection the stored password never takes part in the login
//! ([`Engine::password_logs_in`]), and a key's passphrase never stands in for it: that opens a
//! file on this machine and goes to no server. A password that is needed and not stored is asked
//! for by the window ([`EngineError::LoginPasswordNeeded`]) before anything reaches the server;
//! the answer is `secrets.provide_password` (`GuiOnly`), stored in the vault or held in memory
//! for the next shell only. An MCP call asks nobody.

use std::{collections::HashMap, sync::Mutex};

use rc_vault::{ExposeSecret as _, SecretString};

use crate::recover::LockOrRecover as _;
use crate::{
    AuthMethod, Connection, ConnectionId, CredentialFields, CredentialPatch, Engine, EngineError,
    Outcome, ProvidePasswordRequest, SaveCredentialRequest, SecretChange, SecretKind,
};

/// The passwords typed for one use, by connection; gone with the shell they were typed for.
#[derive(Default)]
pub(crate) struct TypedPasswords(Mutex<HashMap<ConnectionId, SecretString>>);

impl Engine {
    /// `secrets.provide_password`: stored as the connection's password - its shared credential's
    /// when it takes its secrets from one - or held for its next shell.
    ///
    /// # Errors
    ///
    /// The connection is missing, the password is blank, or - to store it - the vault is locked
    /// or absent.
    pub(crate) async fn provide_password(
        &self,
        request: &ProvidePasswordRequest,
    ) -> Result<Outcome, EngineError> {
        let id = request.connection_id;
        let connection = self.db()?.connection(id).await?;
        if request.password.secret().expose_secret().trim().is_empty() {
            return Err(EngineError::SecretEmpty);
        }
        if !request.store {
            self.remember_secret(request.password.secret());
            self.typed_passwords()
                .insert(id, request.password.secret().clone());
            return Ok(Outcome::Connection { connection });
        }
        match connection.credential_id {
            Some(credential) => {
                self.save_credential(&SaveCredentialRequest {
                    fields: CredentialFields::Update {
                        id: credential,
                        patch: CredentialPatch::default(),
                    },
                    secrets: vec![SecretChange::Set {
                        kind: SecretKind::Password,
                        value: request.password.clone(),
                    }],
                })
                .await?;
                Ok(Outcome::Connection { connection })
            }
            None => {
                self.set_secret(id, SecretKind::Password, &request.password)
                    .await
            }
        }
    }

    /// The password typed for the next shell of connection `id`.
    pub(crate) fn typed_password(&self, id: ConnectionId) -> Option<SecretString> {
        self.typed_passwords().get(&id).cloned()
    }

    /// The shell the password was typed for is there, or is not coming: it is forgotten. A login
    /// that stopped at the question for the server's key comes again once it is answered.
    pub(crate) fn forget_typed_password(
        &self,
        id: ConnectionId,
        opened: &Result<Outcome, EngineError>,
    ) {
        if !matches!(
            opened,
            Err(EngineError::HostKeyUnknown { .. } | EngineError::HostKeyChanged { .. })
        ) {
            self.drop_typed_password(id);
        }
    }

    /// Forgets the password typed for connection `id`: what it was typed for is done.
    pub(crate) fn drop_typed_password(&self, id: ConnectionId) {
        self.typed_passwords().remove(&id);
    }

    /// Whether the stored password of `connection` is one to log in with: not on a connection
    /// that logs in with a key or the agent, whose password is for the login script alone. A
    /// shared credential's password is the login's by its nature.
    pub(crate) fn password_logs_in(connection: &Connection) -> bool {
        connection.credential_id.is_some()
            || !matches!(connection.auth_method, AuthMethod::Key | AuthMethod::Agent)
    }

    fn typed_passwords(&self) -> std::sync::MutexGuard<'_, HashMap<ConnectionId, SecretString>> {
        self.inner
            .typed_passwords
            .0
            .lock_or_recover("typed_passwords")
    }
}
