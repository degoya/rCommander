//! Opening the vault without the master password (RC-130-104), with a second key the system's
//! keychain holds. The keychain never sees the vault's key and the database never the second one:
//! the vault's key is sealed under a random *device key*, and only both halves open the vault. The
//! sealed half is bound to the entry's id and to the salt of the master password it was made under,
//! so it fits no other database and no later master password.
//!
//! Where the halves lie, who may ask and how often is the engine's (`rc-engine`'s `system_unlock`).

use std::{fmt, sync::Arc};

use zeroize::Zeroizing;

use crate::{
    MasterPassword, Result, Vault, VaultError, VaultStateKind,
    aead::{self, VERIFIER_AAD, VERIFIER_PLAINTEXT},
    kdf::VaultKey,
};

/// What runs each time a vault is locked, whatever locks it and open or not. It runs under the vault's
/// lock: it must return at once and not come back to the vault.
pub type LockHook = Arc<dyn Fn() + Send + Sync>;

/// The two halves [`Vault::seal_for_system`] made.
pub struct SystemHalves {
    /// For the system's keychain, and only there.
    pub device_key: Zeroizing<Vec<u8>>,
    /// The salt of the master password it was made under.
    pub salt: Vec<u8>,
    /// For the database: the vault's key under the device key.
    pub sealed: Vec<u8>,
}

impl fmt::Debug for SystemHalves {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SystemHalves([redacted])")
    }
}

/// What the seal checks besides the key: the keychain entry's id and the master password's salt.
fn associated_data(entry: &str, salt: &[u8]) -> Vec<u8> {
    let mut data = format!("vault_system_unlock/sealed/{entry}/").into_bytes();
    data.extend_from_slice(salt);
    data
}

impl Vault {
    /// Two halves that together open this vault, for the keychain's `entry`. Asks for the master
    /// password, whatever the vault's state, and leaves that state as it is.
    ///
    /// # Errors
    ///
    /// As [`Vault::unlock`].
    pub async fn seal_for_system(
        &self,
        password: &MasterPassword,
        entry: &str,
    ) -> Result<SystemHalves> {
        let _ops = self.shared.ops.lock().await;
        let (key, salt) = self.verified_key(password).await?;
        let device = VaultKey::random();
        let sealed = aead::seal(&device, &associated_data(entry, &salt), key.bytes())?;
        Ok(SystemHalves {
            device_key: Zeroizing::new(device.bytes().to_vec()),
            salt,
            sealed,
        })
    }

    /// Opens the vault with both halves of `entry`. No failure counts as a wrong password.
    ///
    /// # Errors
    ///
    /// [`VaultError::Absent`]; [`VaultError::Locked`] when the vault was open or locked in this process
    /// before, whatever opened it; [`VaultError::Undecryptable`] when the halves do not fit each other,
    /// the entry, or the master password in force; or the database fails. The vault stays as it was.
    pub async fn open_from_system(
        &self,
        entry: &str,
        device_key: &[u8],
        salt: &[u8],
        sealed: &[u8],
    ) -> Result<()> {
        let _ops = self.shared.ops.lock().await;
        let Some(meta) = self.shared.db.vault_meta().await? else {
            return Err(VaultError::Absent);
        };
        if meta.salt != salt {
            return Err(VaultError::Undecryptable);
        }
        let device = VaultKey::from_slice(device_key).ok_or(VaultError::Undecryptable)?;
        let opened = aead::open(&device, &associated_data(entry, salt), sealed)?;
        let key = VaultKey::from_slice(&opened).ok_or(VaultError::Undecryptable)?;
        // The vault's own check, so a half that opens to another key opens nothing.
        let verified = aead::open(&key, VERIFIER_AAD, &meta.verifier)?;
        if verified.as_slice() != VERIFIER_PLAINTEXT {
            return Err(VaultError::Undecryptable);
        }
        let now = self.now();
        // Under one hold of the machine: a lock that comes first is seen, one that comes later locks.
        let mut machine = self.machine();
        if machine.was_spent() {
            return match machine.status(now).state {
                VaultStateKind::Unlocked => Ok(()),
                VaultStateKind::Absent => Err(VaultError::Absent),
                VaultStateKind::Locked => Err(VaultError::Locked),
            };
        }
        self.shared.db.hold_vault_key(Some(meta.salt));
        machine.unlocked(key, now);
        Ok(())
    }

    /// Whether this process ever opened the vault, by whatever way, or was told to lock it: then only
    /// the master password opens it.
    #[must_use]
    pub fn was_spent(&self) -> bool {
        self.machine().was_spent()
    }

    /// `hook` runs from now on each time the vault is locked, open or not.
    pub fn on_lock(&self, hook: LockHook) {
        self.machine().set_on_lock(hook);
    }
}

#[cfg(test)]
#[path = "system_tests.rs"]
mod tests;
