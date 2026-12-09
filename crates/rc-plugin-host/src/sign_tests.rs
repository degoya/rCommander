use ed25519_dalek::SigningKey;

use super::*;

#[test]
fn a_detached_signature_verifies_and_another_digest_or_key_does_not() {
    let key = SigningKey::from_bytes(&[5; 32]);
    let other = SigningKey::from_bytes(&[6; 32]);
    let signature = sign_detached(&key, &[1; 32]);
    verify_detached(&key.verifying_key(), &[1; 32], &signature).expect("verifies");
    verify_detached_bytes(&key.verifying_key(), &[1; 32], signature.as_bytes()).expect("bytes");
    assert!(verify_detached(&key.verifying_key(), &[2; 32], &signature).is_err());
    assert!(verify_detached(&other.verifying_key(), &[1; 32], &signature).is_err());
    assert!(verify_detached(&key.verifying_key(), &[1; 32], "not base64!").is_err());
}

/// RC-120-26: the identity as a key, with `R` the identity and `s` zero, is a signature
/// `Verifier::verify` accepts for every digest; the strict check refuses it.
#[test]
fn a_small_order_key_verifies_no_digest() {
    let mut identity = [0_u8; 32];
    identity[0] = 1;
    let key = VerifyingKey::from_bytes(&identity).expect("the identity decodes");
    // `R` the identity (1, then zeros), `s` zero: 64 bytes in base64.
    let signature =
        "AQAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA==";
    let mut raw = [0_u8; 64];
    raw[0] = 1;
    let lax = ed25519_dalek::Verifier::verify(&key, &[7; 32], &Signature::from_bytes(&raw));
    assert!(lax.is_ok(), "the legacy check lets it through");
    assert!(verify_detached(&key, &[7; 32], signature).is_err());
}
