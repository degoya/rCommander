use rc_plugin_types::{Failure, FailureKind};
use rc_vfs::PluginWords;

use super::{told_code, without_placeholders};

#[test]
fn a_placeholder_without_a_value_becomes_an_ellipsis() {
    for (text, told) in [
        (
            "The token {token} has expired",
            "The token \u{2026} has expired",
        ),
        ("{a}{b_2}", "\u{2026}\u{2026}"),
        ("Use {} or { x } or {open", "Use {} or { x } or {open"),
        ("Nothing to fill in", "Nothing to fill in"),
    ] {
        assert_eq!(without_placeholders(text), told);
    }
}

#[test]
fn a_plugins_code_is_told_with_its_text_only() {
    let words = PluginWords {
        plugin: "A vault".to_owned(),
        text: "The token has expired".to_owned(),
    };
    let own = Failure::coded(FailureKind::Other, "vault.token_expired");
    let hosts = Failure::coded(FailureKind::Other, "plugin_timeout");
    assert_eq!(told_code(&own, Some(&words)), "vault.token_expired");
    assert_eq!(told_code(&own, None), "plugin_failed");
    assert_eq!(told_code(&hosts, None), "plugin_timeout");
    let none = Failure::new(FailureKind::Other);
    assert_eq!(told_code(&none, None), "plugin_failed");
}
