//! Opening the vault through the system's keychain (RC-130-104): off until a person switches it on
//! with the master password, and good for the vault's first opening after the start only.
//!
//! The keychain holds a random key made for this alone, the database the vault's key sealed under
//! it (`rc_vault`'s `system`, `rc_db`'s `system_unlock`); neither opens anything without the other,
//! and the master password lies nowhere. Whatever goes wrong ends at the question for the master
//! password: nothing here locks anyone out, and nothing opens the vault by mistake.
//!
//! **Who may use it.** Nothing here is a [`crate::Command`], a setting or an event with content, so
//! no key, no MCP call and no plugin reaches it: the window calls these methods, and they refuse
//! inside an MCP dispatch all the same. Only [`Engine::attach_system_unlock`] brings it to life, which
//! the window alone calls - `rcommander mcp` never opens a vault this way. The one try is a
//! [`SystemAttempt`], handed out once and only while the vault was neither open nor locked by
//! anyone here, and no process of this database locked its vault since this window started.
//!
//! Logged are the step and the keychain's kind of failure, never an entry, never a key.

use std::{
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::Duration,
};

use rc_db::SystemSeal;
use rc_vault::{VaultError, VaultStateKind};

use crate::{Engine, EngineError, EngineEvent, SecretParam, read_guard::from_mcp};

mod keychain;
mod locks;

pub(crate) use keychain::is_own_entry;
pub use keychain::{DeviceKey, Keychain, KeychainError, system_keychain};
use locks::still_first;

/// How long the keychain may take: it may ask the person for a password of its own.
const KEYCHAIN_LIMIT: Duration = Duration::from_millis(if cfg!(test) { 1500 } else { 30_000 });

/// How long the look whether there is a keychain at all may take.
const LOOK_LIMIT: Duration = Duration::from_secs(5);

/// The engine's part in it, empty until the window attaches a keychain.
#[derive(Default)]
pub(crate) struct SystemUnlock {
    attached: OnceLock<Attached>,
    /// Whether the sealed half is there, as last seen.
    on: AtomicBool,
    /// Whether the one try was handed out.
    tried: AtomicBool,
    /// Whether nobody waits for the try's answer any more.
    dropped: AtomicBool,
    /// The locks of the vault not counted yet for the other windows (`locks.rs`).
    uncounted: Arc<AtomicUsize>,
}

struct Attached {
    keychain: Arc<dyn Keychain>,
    /// How often a vault of this database had locked as this window started; without it no try.
    locks: Option<i64>,
}

/// What the settings show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SystemUnlockState {
    Off,
    On,
    /// Off, and this system offers no keychain to switch it on with.
    Unavailable,
}

/// What the try came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SystemOpening {
    /// The vault is open.
    Opened,
    /// It is not: the master password is asked for.
    Refused,
    /// The halves do not fit any more: switched off, and the master password is asked for.
    SwitchedOff,
}

/// What switching it off left behind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SystemUnlockOff {
    /// Both halves are gone.
    Clean,
    /// The keychain kept its entry, worthless without the other half; tried again at each start.
    EntryLeft,
}

/// The one try after the start, consumed by running it.
pub struct SystemAttempt {
    engine: Engine,
}

impl std::fmt::Debug for SystemAttempt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SystemAttempt")
    }
}

impl SystemAttempt {
    /// Asks the keychain and opens the vault with what it gave.
    pub async fn run(self) -> SystemOpening {
        let opening = self.engine.open_through_system().await;
        if opening == SystemOpening::Opened {
            self.engine.publish(EngineEvent::VaultUnlocked);
        }
        opening
    }
}

impl Engine {
    /// Gives the window's engine the `keychain`, after its database and vault. Reads whether opening
    /// through the system is on, and tries again to delete the entries an earlier switching off had to leave.
    pub async fn attach_system_unlock(&self, keychain: Arc<dyn Keychain>) {
        let (Ok(db), Some(_)) = (self.db().cloned(), self.vault()) else {
            return;
        };
        let locks = match db.vault_locks().await {
            Ok(locks) => Some(locks),
            Err(error) => {
                tracing::warn!(%error, "the vault's locks were not read; no opening through the system");
                None
            }
        };
        let unlock = &self.inner.system_unlock;
        match db.system_seal().await {
            Ok(seal) => unlock.on.store(seal.is_some(), Ordering::Release),
            Err(error) => tracing::warn!(%error, "opening through the system was not read"),
        }
        if unlock.attached.set(Attached { keychain, locks }).is_err() {
            return;
        }
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            let engine = self.clone();
            runtime.spawn(async move {
                if let Err(error) = db.adopt_system_leftovers().await {
                    tracing::warn!(%error, "a restore's leftover entries were not read");
                }
                engine.delete_leftovers().await
            });
        }
    }

    /// Whether opening through the system is on, as this window last saw it.
    #[must_use]
    pub fn system_unlock_on(&self) -> bool {
        self.inner.system_unlock.on.load(Ordering::Acquire)
    }

    /// What the settings show; looks for a keychain while it is off.
    pub async fn system_unlock_state(&self) -> SystemUnlockState {
        if from_mcp() {
            return SystemUnlockState::Unavailable;
        }
        let Some(attached) = self.inner.system_unlock.attached.get() else {
            return SystemUnlockState::Unavailable;
        };
        if self.system_unlock_on() {
            return SystemUnlockState::On;
        }
        match within(LOOK_LIMIT, attached.keychain.look()).await {
            Ok(()) => SystemUnlockState::Off,
            Err(_) => SystemUnlockState::Unavailable,
        }
    }

    /// The one try to open the locked vault through the system: `None` while it is off, once it was
    /// handed out, once the vault was open here by any way, and inside an MCP dispatch. Only the
    /// window asks, where it would ask for the master password.
    #[must_use]
    pub fn system_attempt(&self) -> Option<SystemAttempt> {
        if from_mcp() {
            return None;
        }
        let unlock = &self.inner.system_unlock;
        let vault = self.vault()?;
        let may = unlock.attached.get()?.locks.is_some()
            && self.system_unlock_on()
            && !vault.was_spent()
            && vault.status().state == VaultStateKind::Locked;
        if !may || unlock.tried.swap(true, Ordering::AcqRel) {
            return None;
        }
        Some(SystemAttempt {
            engine: self.clone(),
        })
    }

    /// Nobody waits for the try's answer any more - the question was cancelled: what the keychain
    /// still gives opens nothing. Before the try was handed out this does nothing.
    pub fn drop_system_attempt(&self) {
        let unlock = &self.inner.system_unlock;
        if unlock.tried.load(Ordering::Acquire) {
            unlock.dropped.store(true, Ordering::Release);
        }
    }

    async fn open_through_system(&self) -> SystemOpening {
        let (Some(attached), Some(vault), Ok(db)) = (
            self.inner.system_unlock.attached.get(),
            self.vault(),
            self.db(),
        ) else {
            return SystemOpening::Refused;
        };
        let seal = match db.system_seal().await {
            Ok(Some(seal)) => seal,
            // Switched off, or a new master password, in another window.
            Ok(None) => {
                self.inner.system_unlock.on.store(false, Ordering::Release);
                return SystemOpening::Refused;
            }
            Err(error) => {
                tracing::warn!(%error, "opening through the system was not read");
                return SystemOpening::Refused;
            }
        };
        if !still_first(db, attached.locks).await {
            return SystemOpening::Refused;
        }
        let key = match within(KEYCHAIN_LIMIT, attached.keychain.read(&seal.entry)).await {
            Ok(key) => key,
            Err(KeychainError::NotFound) => return self.halves_do_not_fit(&seal).await,
            Err(error) => {
                tracing::warn!(%error, "the system's keychain did not open the vault");
                return SystemOpening::Refused;
            }
        };
        // The keychain may have taken its time: a vault locked meanwhile, here or in another window,
        // wants the master password.
        if vault.was_spent() {
            return if vault.status().state == VaultStateKind::Unlocked {
                SystemOpening::Opened
            } else {
                SystemOpening::Refused
            };
        }
        if !still_first(db, attached.locks).await
            || self.inner.system_unlock.dropped.load(Ordering::Acquire)
        {
            return SystemOpening::Refused;
        }
        match vault
            .open_from_system(&seal.entry, &key, &seal.salt, &seal.sealed)
            .await
        {
            Ok(()) if still_first(db, attached.locks).await => SystemOpening::Opened,
            // Another process locked while this one opened: the lock wins.
            Ok(()) => {
                vault.lock();
                SystemOpening::Refused
            }
            Err(VaultError::Undecryptable | VaultError::Malformed) => {
                self.halves_do_not_fit(&seal).await
            }
            Err(error) => {
                tracing::warn!(
                    code = error.code(),
                    "the vault was not opened through the system"
                );
                SystemOpening::Refused
            }
        }
    }

    /// The halves of `seal` open nothing: switched off, unless another window switched it on anew.
    async fn halves_do_not_fit(&self, seal: &SystemSeal) -> SystemOpening {
        tracing::warn!("the system's keychain does not fit the vault; opening through it is off");
        let Ok(db) = self.db() else {
            return SystemOpening::Refused;
        };
        match db.forget_system_seal_of(&seal.entry).await {
            Ok(true) => {
                self.inner.system_unlock.on.store(false, Ordering::Release);
                self.delete_leftovers().await;
                SystemOpening::SwitchedOff
            }
            Ok(false) => SystemOpening::Refused,
            Err(error) => {
                tracing::warn!(%error, "opening through the system was not switched off");
                SystemOpening::Refused
            }
        }
    }

    /// Switches opening through the system on, with the master password: a new key for the keychain,
    /// and the vault's key sealed under it for the database. The entry is noted before it is written,
    /// so one left by a failure or a crash is deleted later.
    ///
    /// # Errors
    ///
    /// [`EngineError::GuiOnly`] inside an MCP dispatch, a wrong master password or no vault as
    /// `vault.unlock`, [`EngineError::Keychain`], or the database fails; it stays off then.
    pub async fn switch_system_unlock_on(&self, password: &SecretParam) -> Result<(), EngineError> {
        let attached = self.system_unlock_for_a_person()?;
        let password = rc_vault::MasterPassword::from(password.secret().clone());
        let _writes = self.inner.secret_writes.lock().await;
        let db = self.db()?;
        let entry = hex::encode(rand::random::<[u8; 16]>());
        let halves = self
            .vault_handle()
            .await?
            .seal_for_system(&password, &entry)
            .await?;
        db.note_system_entry(&entry).await?;
        let stored = within(
            KEYCHAIN_LIMIT,
            attached.keychain.store(&entry, halves.device_key),
        )
        .await
        .map_err(EngineError::Keychain);
        let stored = match stored {
            Ok(()) => db
                .store_system_seal(&SystemSeal {
                    entry: entry.clone(),
                    salt: halves.salt,
                    sealed: halves.sealed,
                })
                .await
                .map_err(EngineError::from),
            Err(error) => Err(error),
        };
        match &stored {
            Ok(()) => self.inner.system_unlock.on.store(true, Ordering::Release),
            // The keychain may still write it: it stays noted for a later start.
            Err(EngineError::Keychain(KeychainError::NoAnswer)) => {}
            Err(_) => db.system_entry_due(&entry).await?,
        }
        // The entry of the time before, or this one when it came to nothing.
        self.delete_leftovers().await;
        stored
    }

    /// Switches it off: the sealed half first, then the keychain's entry.
    ///
    /// # Errors
    ///
    /// [`EngineError::GuiOnly`] inside an MCP dispatch, or the database fails; it stays on then.
    pub async fn switch_system_unlock_off(&self) -> Result<SystemUnlockOff, EngineError> {
        self.system_unlock_for_a_person()?;
        self.forget_system_unlock().await
    }

    fn system_unlock_for_a_person(&self) -> Result<&Attached, EngineError> {
        if from_mcp() {
            return Err(EngineError::GuiOnly {
                command: "vault.system_unlock",
            });
        }
        self.inner
            .system_unlock
            .attached
            .get()
            .ok_or(EngineError::Keychain(KeychainError::Unavailable))
    }

    /// Deletes both halves, whoever asks: a new master password, the vault's removal and a restore
    /// end here too.
    pub(crate) async fn forget_system_unlock(&self) -> Result<SystemUnlockOff, EngineError> {
        self.db()?.forget_system_seal().await?;
        self.inner.system_unlock.on.store(false, Ordering::Release);
        Ok(self.delete_leftovers().await)
    }

    /// Deletes the keychain's entries nothing uses any more; one it keeps stays noted.
    async fn delete_leftovers(&self) -> SystemUnlockOff {
        let Ok(db) = self.db() else {
            return SystemUnlockOff::Clean;
        };
        let entries = match db.system_leftovers().await {
            Ok(entries) => entries,
            Err(error) => {
                tracing::warn!(%error, "the keychain's leftover entries were not read");
                return SystemUnlockOff::EntryLeft;
            }
        };
        if entries.is_empty() {
            return SystemUnlockOff::Clean;
        }
        // Without a keychain - a run without the window - they wait for the window's next start.
        let Some(attached) = self.inner.system_unlock.attached.get() else {
            return SystemUnlockOff::EntryLeft;
        };
        let mut left = SystemUnlockOff::Clean;
        for entry in entries {
            let gone = match within(LOOK_LIMIT, attached.keychain.delete(&entry)).await {
                Ok(()) | Err(KeychainError::NotFound) => db
                    .system_entry_gone(&entry)
                    .await
                    .map_err(|error| error.to_string()),
                Err(error) => Err(error.to_string()),
            };
            if let Err(error) = gone {
                tracing::warn!(error, "an entry stays in the system's keychain for now");
                left = SystemUnlockOff::EntryLeft;
            }
        }
        left
    }
}

/// `call`, given up after `limit`.
async fn within<T>(
    limit: Duration,
    call: impl Future<Output = Result<T, KeychainError>>,
) -> Result<T, KeychainError> {
    tokio::time::timeout(limit, call)
        .await
        .unwrap_or(Err(KeychainError::NoAnswer))
}

#[cfg(test)]
#[path = "system_unlock_tests.rs"]
mod tests;
