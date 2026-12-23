use super::{SecretSourceError, checked_address};

#[test]
fn an_address_is_https_or_this_machine() {
    for (typed, stored) in [
        ("https://vault.example.net", "https://vault.example.net/"),
        (
            " https://vault.example.net:8443/v1 ",
            "https://vault.example.net:8443/v1",
        ),
        ("https://192.0.2.7/", "https://192.0.2.7/"),
        ("http://localhost:8200", "http://localhost:8200/"),
        ("http://127.0.0.1:8200/", "http://127.0.0.1:8200/"),
        ("http://[::1]:8200/", "http://[::1]:8200/"),
        // A name that only looks like another is stored, and shown, as what it is.
        (
            "https://v\u{430}ult.example/",
            "https://xn--vult-53d.example/",
        ),
    ] {
        assert_eq!(
            checked_address(typed, &[47_110]).expect("allowed"),
            stored,
            "{typed}"
        );
    }
}

#[test]
fn every_other_address_is_refused() {
    for typed in [
        "",
        "vault.example.net",
        "http://vault.example.net/",
        "http://127.0.0.2:8200/",
        "http://localhost.example.net/",
        "ftp://vault.example.net/",
        "file:///etc/passwd",
        "https://",
        "https://root:pw@vault.example.net/",
        "https://root@vault.example.net/",
        "https://vault.example.net/ x",
        "https://vault.example\n.net/",
        // rCommander's own MCP server.
        "http://127.0.0.1:47110/",
        "http://localhost:47110/mcp",
        "https://[::1]:47110/",
    ] {
        let refused = checked_address(typed, &[47_110]).expect_err(typed);
        assert!(
            matches!(refused, SecretSourceError::AddressInvalid { .. }),
            "{typed}"
        );
        // The refusal names the rule, never what was typed: it may hold a password.
        assert!(!refused.to_string().contains("pw@"), "{refused}");
    }
}
