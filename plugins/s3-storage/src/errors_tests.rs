use std::collections::BTreeSet;

use super::*;

#[test]
fn the_servers_codes_have_texts() {
    let cases = [
        (403, "InvalidAccessKeyId", codes::WRONG_KEY),
        (403, "SignatureDoesNotMatch", codes::WRONG_KEY),
        (400, "ExpiredToken", codes::BAD_TOKEN),
        (403, "AccessDenied", codes::NO_PERMISSION),
        (403, "", codes::NO_PERMISSION),
        (403, "RequestTimeTooSkewed", codes::CLOCK),
        (404, "NoSuchBucket", codes::NO_BUCKET),
        (503, "SlowDown", codes::SLOW_DOWN),
        (429, "", codes::SLOW_DOWN),
        (403, "InvalidObjectState", codes::ARCHIVED),
        (501, "", codes::NOT_SUPPORTED),
        (500, "InternalError", codes::SERVER_ERROR),
        (301, "", codes::WRONG_ADDRESS),
        (412, "PreconditionFailed", codes::CHANGED),
        (418, "Teapot", codes::REFUSED),
    ];
    for (status, code, wanted) in cases {
        let failure = of_server(status, code, None);
        assert_eq!(failure.code(), Some(wanted), "{status} {code}");
    }
    assert_eq!(
        of_server(404, "NoSuchKey", None),
        Failure::of(FailureKind::NotFound)
    );
}

#[test]
fn a_wrong_region_names_the_right_one() {
    for (status, code) in [
        (301, "PermanentRedirect"),
        (400, "AuthorizationHeaderMalformed"),
        (400, ""),
    ] {
        let failure = of_server(status, code, Some("eu-central-1"));
        assert_eq!(failure.code(), Some(codes::WRONG_REGION));
        assert_eq!(failure.params["region"], "eu-central-1");
    }
}

#[test]
fn a_server_cannot_write_into_a_text() {
    for hostile in ["eu\nclick here", "{status}", "", &"a".repeat(MAX_SHOWN + 1)] {
        let failure = of_server(301, "PermanentRedirect", Some(hostile));
        assert_eq!(failure.code(), Some(codes::WRONG_ADDRESS), "{hostile}");
        assert!(failure.params.is_empty());
    }
    let failure = of_server(400, "Please send your key", None);
    assert_eq!(failure.params["code"], "400");
}

/// The names in `errors.rs`, against the texts of every language.
#[test]
fn every_code_has_its_text() {
    let source = include_str!("errors.rs");
    let named: BTreeSet<&str> = source
        .split("code!(\"")
        .skip(1)
        .filter_map(|rest| rest.split('"').next())
        .collect();
    assert!(named.len() > 20, "{named:?}");
    let prefix = codes::CLOCK.strip_suffix("clock").expect("the plugin's id");
    for (language, texts) in [
        ("en", include_str!("../locales/en.json")),
        ("de", include_str!("../locales/de.json")),
        ("fr", include_str!("../locales/fr.json")),
        ("es", include_str!("../locales/es.json")),
    ] {
        for name in &named {
            assert!(
                texts.contains(&format!("\"{prefix}{name}\": \"")),
                "{language}: {name}"
            );
        }
    }
    let manifest = include_str!("../manifest.toml");
    assert!(manifest.contains(&format!("id = \"{}\"", prefix.trim_end_matches('.'))));
}
