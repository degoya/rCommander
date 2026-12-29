//! The own entry's name, which no secret source may show.

use super::*;

#[test]
fn an_entry_of_ours_is_known_in_any_form_of_its_name() {
    let name = format!("{PREFIX}{}", "ab".repeat(16));
    assert!(is_own_entry(&name));
    assert!(is_own_entry(&name.to_uppercase()));
    assert!(is_own_entry(&format!("LegacyGeneric:target={name}")));
    assert!(!is_own_entry("rCommander"));
    assert!(!is_own_entry("git:https://example.org"));
}

#[test]
fn every_failure_has_a_listed_code() {
    for error in [
        KeychainError::Unavailable,
        KeychainError::NotFound,
        KeychainError::Refused,
        KeychainError::NoAnswer,
        KeychainError::Failed(5),
    ] {
        assert!(KeychainError::ALL_CODES.contains(&error.code()), "{error}");
    }
}

/// The credential manager itself: an entry is written, replaced, read back and deleted.
#[cfg(windows)]
#[tokio::test]
async fn the_credential_manager_keeps_and_deletes_an_entry() {
    let entry = hex::encode(rand::random::<[u8; 16]>());
    let keychain = system_keychain();
    let missing = keychain.read(&entry).await;
    let mut read = Vec::new();
    for key in [vec![1; 32], vec![0, 255, 7]] {
        let stored = keychain.store(&entry, DeviceKey::new(key.clone())).await;
        read.push((key, stored, keychain.read(&entry).await));
    }
    // Deleted before anything is asserted, so a failure leaves none.
    let deleted = keychain.delete(&entry).await;
    assert_eq!(missing.expect_err("none yet"), KeychainError::NotFound);
    for (key, stored, found) in read {
        assert_eq!(stored, Ok(()));
        assert_eq!(*found.expect("read"), key);
    }
    assert_eq!(deleted, Ok(()));
    let gone = keychain.read(&entry).await;
    assert_eq!(gone.expect_err("gone"), KeychainError::NotFound);
    assert_eq!(keychain.delete(&entry).await, Err(KeychainError::NotFound));
}
