//! The system's keychain behind one trait: the Windows credential manager, the macOS login keychain,
//! the Secret Service of a Linux desktop. Each keeps one small entry per database, named by a random
//! id; none of them is asked for anything else.

use std::sync::Arc;

use async_trait::async_trait;
use zeroize::Zeroizing;

#[cfg(any(windows, target_os = "macos"))]
use crate::recover::LogPanic as _;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;

/// The random key of one database, for the keychain and nowhere else; overwritten when dropped.
pub type DeviceKey = Zeroizing<Vec<u8>>;

/// The name every entry starts with, in every keychain.
const PREFIX: &str = "rCommander/vault-unlock/";

/// Why the keychain did not do it; carries nothing of an entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum KeychainError {
    /// This system has none, or none that answers.
    #[error("the system offers no keychain")]
    Unavailable,
    /// There is no such entry.
    #[error("the keychain has no such entry")]
    NotFound,
    /// It is locked, or the person or the system said no.
    #[error("the keychain is locked or refused")]
    Refused,
    /// It did not answer in time.
    #[error("the keychain did not answer in time")]
    NoAnswer,
    /// Any other failure, with the system's own code where it has one.
    #[error("the keychain failed ({0})")]
    Failed(i64),
}

impl KeychainError {
    /// Every code [`KeychainError::code`] answers.
    pub const ALL_CODES: &[&str] = &[
        "keychain_unavailable",
        "keychain_refused",
        "keychain_failed",
    ];

    /// The stable code.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::Unavailable => "keychain_unavailable",
            Self::Refused | Self::NoAnswer => "keychain_refused",
            Self::NotFound | Self::Failed(_) => "keychain_failed",
        }
    }
}

/// A place for the one key of each database.
#[async_trait]
pub trait Keychain: Send + Sync {
    /// Whether there is a keychain at all; asks the person nothing.
    async fn look(&self) -> Result<(), KeychainError>;
    /// Stores `key` under `entry`, for this person on this machine.
    async fn store(&self, entry: &str, key: DeviceKey) -> Result<(), KeychainError>;
    /// The key under `entry`; the system may ask the person first.
    async fn read(&self, entry: &str) -> Result<DeviceKey, KeychainError>;
    /// Deletes `entry`; a locked keychain refuses instead of asking.
    async fn delete(&self, entry: &str) -> Result<(), KeychainError>;
}

/// The keychain of the system this runs on.
#[must_use]
pub fn system_keychain() -> Arc<dyn Keychain> {
    Arc::new(System)
}

/// Whether `target` names an entry of ours: no secret source shows or reads one, or a connection
/// could send it to a server. In any case and place in the name, as Windows compares without case
/// and knows longer forms of a name.
pub(crate) fn is_own_entry(target: &str) -> bool {
    target.to_lowercase().contains(&PREFIX.to_lowercase())
}

struct System;

#[cfg(target_os = "linux")]
#[async_trait]
impl Keychain for System {
    async fn look(&self) -> Result<(), KeychainError> {
        linux::look().await
    }

    async fn store(&self, entry: &str, key: DeviceKey) -> Result<(), KeychainError> {
        linux::store(&name(entry), entry, &key).await
    }

    async fn read(&self, entry: &str) -> Result<DeviceKey, KeychainError> {
        linux::read(entry).await
    }

    async fn delete(&self, entry: &str) -> Result<(), KeychainError> {
        linux::delete(entry).await
    }
}

#[cfg(any(windows, target_os = "macos"))]
#[async_trait]
impl Keychain for System {
    async fn look(&self) -> Result<(), KeychainError> {
        Ok(())
    }

    async fn store(&self, entry: &str, key: DeviceKey) -> Result<(), KeychainError> {
        let name = name(entry);
        blocking(move || platform::write(&name, &key)).await
    }

    async fn read(&self, entry: &str) -> Result<DeviceKey, KeychainError> {
        let name = name(entry);
        blocking(move || platform::read(&name)).await
    }

    async fn delete(&self, entry: &str) -> Result<(), KeychainError> {
        let name = name(entry);
        blocking(move || platform::delete(&name)).await
    }
}

#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
#[async_trait]
impl Keychain for System {
    async fn look(&self) -> Result<(), KeychainError> {
        Err(KeychainError::Unavailable)
    }

    async fn store(&self, _entry: &str, _key: DeviceKey) -> Result<(), KeychainError> {
        Err(KeychainError::Unavailable)
    }

    async fn read(&self, _entry: &str) -> Result<DeviceKey, KeychainError> {
        Err(KeychainError::Unavailable)
    }

    async fn delete(&self, _entry: &str) -> Result<(), KeychainError> {
        Err(KeychainError::Unavailable)
    }
}

#[cfg(target_os = "macos")]
use macos as platform;

/// The credential manager, through the module that has its functions.
#[cfg(windows)]
mod platform {
    use rc_plugin_types::{Failure, FailureKind};

    use super::{DeviceKey, KeychainError};
    use crate::secret_sources::wincred::system_entry;

    fn failed(failure: &Failure) -> KeychainError {
        match failure.kind {
            FailureKind::NotFound => KeychainError::NotFound,
            _ => KeychainError::Failed(
                failure
                    .params
                    .get("error")
                    .and_then(|value| value.parse().ok())
                    .unwrap_or_default(),
            ),
        }
    }

    pub(super) fn write(name: &str, key: &DeviceKey) -> Result<(), KeychainError> {
        system_entry::write(name, key).map_err(|failure| failed(&failure))
    }

    pub(super) fn read(name: &str) -> Result<DeviceKey, KeychainError> {
        system_entry::read(name).map_err(|failure| failed(&failure))
    }

    pub(super) fn delete(name: &str) -> Result<(), KeychainError> {
        system_entry::delete(name).map_err(|failure| failed(&failure))
    }
}

/// The entry's name in the keychain.
#[cfg(any(windows, target_os = "macos", target_os = "linux"))]
fn name(entry: &str) -> String {
    format!("{PREFIX}{entry}")
}

/// `call` on a thread that may wait: the system may put a question of its own up.
#[cfg(any(windows, target_os = "macos"))]
async fn blocking<T: Send + 'static>(
    call: impl FnOnce() -> Result<T, KeychainError> + Send + 'static,
) -> Result<T, KeychainError> {
    tokio::task::spawn_blocking(call)
        .await
        .log_panic("the system's keychain")
        .unwrap_or(Err(KeychainError::Failed(0)))
}

#[cfg(test)]
#[path = "keychain_tests.rs"]
mod tests;
