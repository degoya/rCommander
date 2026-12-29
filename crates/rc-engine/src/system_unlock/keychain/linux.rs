//! Linux: the Secret Service of the desktop (GNOME Keyring, KWallet, KeePassXC) over the session's
//! D-Bus, the key encrypted on its way. A desktop without one, and a session without D-Bus, have no
//! keychain.

use std::collections::HashMap;

use secret_service::{Collection, EncryptionType, Error, SecretService};
use zeroize::Zeroizing;

use super::{DeviceKey, KeychainError};

/// The attribute that says whose entry it is, beside the one that names it.
const APPLICATION: (&str, &str) = ("application", "rcommander-vault-unlock");
const ENTRY: &str = "entry";

/// The message of a D-Bus error is the service's own: it stays out of the log.
fn failed(error: &Error) -> KeychainError {
    match error {
        Error::Locked | Error::Prompt | Error::PromptDisconnected => KeychainError::Refused,
        Error::NoResult => KeychainError::NotFound,
        Error::Unavailable => KeychainError::Unavailable,
        _ => KeychainError::Failed(0),
    }
}

async fn connect() -> Result<SecretService<'static>, KeychainError> {
    SecretService::connect(EncryptionType::Dh)
        .await
        .map_err(|_| KeychainError::Unavailable)
}

fn attributes(entry: &str) -> HashMap<&str, &str> {
    HashMap::from([APPLICATION, (ENTRY, entry)])
}

pub(super) async fn look() -> Result<(), KeychainError> {
    let service = connect().await?;
    service
        .get_default_collection()
        .await
        .map(drop)
        .map_err(|_| KeychainError::Unavailable)
}

/// The collection unlocked; the desktop asks the person for its password where it needs one.
async fn unlock(collection: &Collection<'_>) -> Result<(), KeychainError> {
    if collection
        .is_locked()
        .await
        .map_err(|error| failed(&error))?
    {
        collection.unlock().await.map_err(|error| failed(&error))?;
    }
    collection
        .ensure_unlocked()
        .await
        .map_err(|error| failed(&error))
}

pub(super) async fn store(label: &str, entry: &str, key: &DeviceKey) -> Result<(), KeychainError> {
    let service = connect().await?;
    let collection = service
        .get_default_collection()
        .await
        .map_err(|_| KeychainError::Unavailable)?;
    unlock(&collection).await?;
    collection
        .create_item(
            label,
            attributes(entry),
            key,
            true,
            "application/octet-stream",
        )
        .await
        .map(drop)
        .map_err(|error| failed(&error))
}

/// The default collection when it is locked; `None` when it is open or there is none. A service that
/// does not say is a failure: an empty answer of it proves nothing.
async fn locked_collection<'a>(
    service: &'a SecretService<'_>,
) -> Result<Option<Collection<'a>>, KeychainError> {
    let collection = match service.get_default_collection().await {
        Ok(collection) => collection,
        Err(Error::NoResult) => return Ok(None),
        Err(error) => return Err(failed(&error)),
    };
    let locked = collection
        .is_locked()
        .await
        .map_err(|error| failed(&error))?;
    Ok(locked.then_some(collection))
}

pub(super) async fn read(entry: &str) -> Result<DeviceKey, KeychainError> {
    let service = connect().await?;
    let mut found = service
        .search_items(attributes(entry))
        .await
        .map_err(|error| failed(&error))?;
    if found.unlocked.is_empty() && found.locked.is_empty() {
        // Some services show nothing of a locked collection: unlocked, it is asked again.
        let Some(collection) = locked_collection(&service).await? else {
            return Err(KeychainError::NotFound);
        };
        unlock(&collection).await?;
        found = service
            .search_items(attributes(entry))
            .await
            .map_err(|error| failed(&error))?;
    }
    let item = match (found.unlocked.first(), found.locked.first()) {
        (Some(item), _) => item,
        (None, Some(item)) => {
            item.unlock().await.map_err(|error| failed(&error))?;
            item
        }
        (None, None) => return Err(KeychainError::NotFound),
    };
    item.get_secret()
        .await
        .map(Zeroizing::new)
        .map_err(|error| failed(&error))
}

pub(super) async fn delete(entry: &str) -> Result<(), KeychainError> {
    let service = connect().await?;
    let found = service
        .search_items(attributes(entry))
        .await
        .map_err(|error| failed(&error))?;
    // Deleting a locked one would ask the person for the keychain's password, at a start even.
    // Neither does an empty answer of a locked collection say that the entry is gone.
    let empty = found.unlocked.is_empty() && found.locked.is_empty();
    if !found.locked.is_empty() || (empty && locked_collection(&service).await?.is_some()) {
        return Err(KeychainError::Refused);
    }
    for item in &found.unlocked {
        item.delete().await.map_err(|error| failed(&error))?;
    }
    Ok(())
}
