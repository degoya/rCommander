//! A plugin none of whose versions verifies, as the list shows it (RC-100-79), and the labels of a
//! plugin's own settings (RC-130-18).

use rc_db::Db;
use rc_plugin_host::{
    PluginInstaller, PluginVerifier, installed, key_fingerprint, public_key_base64, sha256_hex,
    test_support::{
        current_secrets_component, secrets_package_speaking, signing_key, viewer_package,
    },
};

use crate::{Command, Outcome, PluginsOutcome, settings::LANGUAGE_KEY, test_support};

const ID: &str = "019d0000-0000-7000-8000-0000000000a1";
const KEY_ID: &str = "older-author-v1";

#[tokio::test]
async fn a_plugin_under_a_key_not_trusted_shows_its_name_version_kind_and_why() {
    let root = tempfile::tempdir().expect("temp dir");
    let engine = test_support::headless(root.path()).await;
    assert!(engine.attach_db(Db::open_in_memory().await.expect("db")));
    let data = root.path().join("data");
    assert!(engine.attach_plugins(data.clone(), None));
    // Installed under a key an older build trusted; this one trusts no such key.
    let older = PluginVerifier::new(false);
    older
        .trust_key_base64(KEY_ID.to_owned(), &public_key_base64(&signing_key(5)))
        .expect("trust");
    let package = viewer_package(ID, "1.0.0", KEY_ID, &signing_key(5), true);
    PluginInstaller::new(installed::plugins_root(&data), older)
        .install_bytes(&package)
        .expect("install");

    let outcome = engine
        .dispatch(Command::ListPlugins { id: None })
        .await
        .expect("list");
    let Outcome::Plugins(outcome) = outcome else {
        panic!("a plugins outcome, got {outcome:?}");
    };
    let PluginsOutcome::List { plugins, .. } = *outcome else {
        panic!("a list");
    };
    let plugin = &plugins[0];
    assert_eq!(
        (
            plugin.name.as_str(),
            plugin.kind.as_str(),
            plugin.version.as_deref()
        ),
        ("CSV table", "viewer", None),
        "named by its manifest, and nothing runs"
    );
    assert_eq!(plugin.refused.as_deref(), Some("plugin_key_untrusted"));
    assert!(
        plugin.signed,
        "signed, by a key not trusted here: never \"unsigned\""
    );
    assert_eq!(plugin.versions[0].version, "1.0.0");
    assert_eq!(
        plugin.versions[0].refused.as_deref(),
        Some("plugin_key_untrusted")
    );
}

/// A setting is named in the plugin's own words: the person's language, English without it, and
/// the manifest's key for a setting without a text (RC-130-18).
#[tokio::test]
async fn a_plugin_s_setting_has_its_label_in_the_persons_language() {
    let settings = r#"
[[settings]]
key = "minutes"
type = "text"
default = "30"

[[settings]]
key = "plain"
type = "text"
"#;
    let locale = |language: &str, minutes: &str| {
        let texts = serde_json::json!({
            "name": "Test source",
            "description": "A source for tests.",
            "codes": { format!("{ID}.setting.minutes"): minutes },
        });
        (language.to_owned(), texts.to_string().into_bytes())
    };
    let locales = [
        locale("de", "Minuten\nje Ausleihe"),
        locale("en", "Minutes a loan"),
    ];
    let key = signing_key(9);
    let bytes = secrets_package_speaking(
        ID,
        ("tests-v1", &key),
        &current_secrets_component(),
        settings,
        &locales,
    );
    for (language, expected) in [("de", "Minuten je Ausleihe"), ("fr", "Minutes a loan")] {
        let root = tempfile::tempdir().expect("temp dir");
        let engine = test_support::headless(root.path()).await;
        let db = Db::open_in_memory().await.expect("db");
        db.set(LANGUAGE_KEY, &language).await.expect("language");
        assert!(engine.attach_db(db));
        assert!(engine.attach_plugins(root.path().join("data"), None));
        let path = root.path().join("source.rcplug");
        std::fs::write(&path, &bytes).expect("write");
        engine
            .dispatch(Command::InstallPlugin {
                path: path.display().to_string(),
                fingerprint: Some(key_fingerprint(&key.verifying_key())),
                digest: sha256_hex(&bytes),
            })
            .await
            .expect("installed");
        let outcome = engine
            .dispatch(Command::ListPlugins { id: None })
            .await
            .expect("list");
        let Outcome::Plugins(outcome) = outcome else {
            panic!("a plugins outcome, got {outcome:?}");
        };
        let PluginsOutcome::List { plugins, .. } = *outcome else {
            panic!("a list");
        };
        let labels: Vec<_> = plugins[0]
            .settings
            .iter()
            .map(|setting| (setting.name.as_str(), setting.label.as_str()))
            .collect();
        assert_eq!(labels, [("minutes", expected), ("plain", "plain")]);
    }
}
