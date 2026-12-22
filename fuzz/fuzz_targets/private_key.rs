//! A private key file as the connection manager reads it (`rc_remote::private_key::inspect`,
//! RC-120-95): OpenSSH, PEM, PKCS#8 and PuTTY's `.ppk`, without a passphrase and with one. It is
//! a key or an error, never a panic, and a key derivation outside the bounds is refused before
//! it runs - an input that hangs is a finding.

#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let text = String::from_utf8_lossy(data);
    let plain = rc_remote::private_key::inspect(&text, None);
    if plain.is_err() {
        let _ = std::hint::black_box(rc_remote::private_key::inspect(&text, Some("fuzz")));
    }
});
