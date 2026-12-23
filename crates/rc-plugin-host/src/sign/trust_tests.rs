use ed25519_dalek::SigningKey;

use super::*;

fn key(seed: u8) -> VerifyingKey {
    SigningKey::from_bytes(&[seed; 32]).verifying_key()
}

#[test]
fn trust_is_shared_between_clones_and_revoking_says_whether_it_was_trusted() {
    let store = TrustStore::new();
    let clone = store.clone();
    store.trust("release".to_owned(), key(1)).expect("trust");
    assert_eq!(clone.key("release").expect("read"), Some(key(1)));
    assert_eq!(clone.key_ids().expect("ids"), ["release"]);
    assert!(store.revoke("release").expect("revoke"));
    assert!(!store.revoke("release").expect("revoke"));
    assert_eq!(clone.key("release").expect("read"), None);
}

#[test]
fn an_empty_key_id_is_refused() {
    assert!(TrustStore::new().trust("  ".to_owned(), key(1)).is_err());
}

#[test]
fn fingerprints_are_stable_lower_case_hex_and_wrong_lengths_no_key() {
    let fingerprint = key_fingerprint(&key(3));
    assert_eq!(fingerprint.len(), 64);
    assert!(
        fingerprint
            .chars()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
    );
    assert_eq!(fingerprint, key_fingerprint(&key(3)));
    assert!(decode_public_key("aGVsbG8=").is_err());
}

#[test]
fn a_key_is_found_by_the_id_it_is_trusted_under() {
    let store = TrustStore::new();
    assert_eq!(store.key_id_of(&key(1)).expect("read"), None);
    for key_id in ["second", "first"] {
        store.trust(key_id.to_owned(), key(1)).expect("trust");
    }
    store.trust("another".to_owned(), key(2)).expect("trust");
    assert_eq!(
        store.key_id_of(&key(1)).expect("read").as_deref(),
        Some("first")
    );
    assert_eq!(store.key_id_of(&key(3)).expect("read"), None);
}
