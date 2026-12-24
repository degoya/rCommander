//! The preview's words for a right (RC-130-16).

use super::*;

#[test]
fn every_right_has_words_and_a_capability_keeps_its_name() {
    for right in rc_plugin_host::RIGHTS {
        assert_ne!(in_words(right), *right, "no words");
    }
    assert_eq!(
        in_words("net_http localhost:8087"),
        "net_http localhost:8087"
    );
    assert!(in_words(&format!("{ADDED_KIND}connection")).contains("connection"));
    let sent = in_words(&format!("{ADDED_SENT}access_key, secret_key"));
    assert!(sent.contains("access_key, secret_key") && !sent.starts_with(ADDED_SENT));
}
