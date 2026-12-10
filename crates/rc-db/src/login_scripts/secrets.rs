//! A login script's own secrets: rc-vault ciphertexts in `login_script_secrets.value_enc`, with
//! `"login_script_secrets/value_enc/<id>"` as associated data. The database moves bytes; the
//! caller seals the value for the row it is given, inside the transaction that writes it
//! (`secret_slot.rs`, shared with the inventory sources' slots).

use sqlx::Connection as _;

use super::{LoginScriptError, LoginScriptId, ScriptResult, ScriptSecretLabel, require_script};
use crate::{
    Db,
    secret_slot::{self, SecretTable},
};

/// The table of a script's secrets; the first part of their associated data.
pub const SCRIPT_SECRETS_TABLE: &str = "login_script_secrets";

/// The column that holds a script secret's ciphertext.
pub const SCRIPT_SECRET_COLUMN: &str = "value_enc";

impl Db {
    /// The ciphertext of secret `id` of `script`; `None` when the script has no such secret.
    ///
    /// # Errors
    ///
    /// The read fails.
    pub async fn login_script_secret(
        &self,
        script: LoginScriptId,
        id: i64,
    ) -> ScriptResult<Option<Vec<u8>>> {
        Ok(sqlx::query_scalar(
            "SELECT value_enc FROM login_script_secrets WHERE id = ? AND script_id = ?",
        )
        .bind(id)
        .bind(script.0)
        .fetch_optional(self.readers())
        .await?)
    }

    /// Stores a secret under `label` with `script`, replacing the value of a secret with that
    /// label (ignoring ASCII case). `seal` gets the row id for the associated data and answers
    /// the ciphertext; when it fails nothing is written and its error comes back inside `Ok`.
    ///
    /// # Errors
    ///
    /// The script missing, the label blank, [`crate::DbError::VaultChanged`] when the vault key
    /// this process holds is no longer the vault's ([`Db::hold_vault_key`]), or the write fails.
    pub async fn store_login_script_secret<E>(
        &self,
        script: LoginScriptId,
        label: &str,
        seal: impl FnOnce(&str) -> Result<Vec<u8>, E>,
    ) -> ScriptResult<Result<ScriptSecretLabel, E>> {
        let label = label.trim();
        if label.is_empty() {
            return Err(LoginScriptError::LabelEmpty);
        }
        let mut writer = self.writer().await;
        let mut tx = writer.begin_with("BEGIN IMMEDIATE").await?;
        require_script(&mut tx, script).await?;
        self.check_vault_key(&mut tx).await?;
        let (id, label) = match secret_slot::seal_into_row(
            &mut tx,
            SecretTable::LoginScript,
            script.0,
            label,
            seal,
        )
        .await?
        {
            Ok(stored) => stored,
            Err(error) => return Ok(Err(error)),
        };
        tx.commit().await?;
        Ok(Ok(ScriptSecretLabel { id, label }))
    }

    /// Removes secret `id` from `script`.
    ///
    /// # Errors
    ///
    /// [`LoginScriptError::SecretNotFound`], or the write fails.
    pub async fn delete_login_script_secret(
        &self,
        script: LoginScriptId,
        id: i64,
    ) -> ScriptResult<()> {
        let mut writer = self.writer().await;
        let done = sqlx::query("DELETE FROM login_script_secrets WHERE id = ? AND script_id = ?")
            .bind(id)
            .bind(script.0)
            .execute(&mut *writer)
            .await?;
        if done.rows_affected() == 0 {
            return Err(LoginScriptError::SecretNotFound { script, id });
        }
        Ok(())
    }
}
