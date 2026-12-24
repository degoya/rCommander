//! The form of a connection plugin and what is taken from a person.

use std::collections::BTreeMap;

use rc_db::{MAX_FIELD_CHARS, PluginConnection, PluginConnectionId};
use rc_plugin_host::{
    InstalledPlugin, installed, sha256_hex,
    test_support::{connection_package, current_connection_component, signing_key},
};

use super::{checked_address, checked_fields, plugin_info, signed_slots, unready};
use crate::{ConnectionFieldKind, PluginConnectionsError};

const ID: &str = "019d0000-0000-7000-8000-0000000000e1";

/// The test connection plugin as it lies installed in a folder of its own.
async fn package() -> (tempfile::TempDir, InstalledPlugin) {
    let (root, engine) = crate::test_support::engine_with_db(&[]).await;
    assert!(engine.attach_plugins(root.path().join("data"), None));
    let key = signing_key(9);
    let bytes = connection_package(ID, "store-v1", &key, &current_connection_component());
    let path = root.path().join("store.rcplug");
    std::fs::write(&path, &bytes).expect("write");
    engine
        .dispatch(crate::Command::InstallPlugin {
            path: path.display().to_string(),
            fingerprint: Some(rc_plugin_host::key_fingerprint(&key.verifying_key())),
            digest: sha256_hex(&bytes),
        })
        .await
        .expect("installed");
    let mut found = installed::list(&root.path().join("data")).expect("listed");
    (root, found.remove(0))
}

#[test]
fn an_address_is_https_or_this_machine() {
    for (typed, stored) in [
        (
            " https://storage.example.net ",
            "https://storage.example.net/",
        ),
        (
            "https://storage.example.net:9000/base",
            "https://storage.example.net:9000/base",
        ),
        ("http://localhost:9000", "http://localhost:9000/"),
        ("http://127.0.0.1:9000/", "http://127.0.0.1:9000/"),
        ("http://[::1]:9000/", "http://[::1]:9000/"),
    ] {
        let checked = checked_address(typed, &[7411]).expect(typed);
        assert_eq!(checked, stored);
    }
    for typed in [
        "",
        "storage.example.net",
        "http://storage.example.net/",
        "http://localhost.example.net/",
        "ftp://storage.example.net/",
        "https://canary-user:canary-word@storage.example.net/",
        "https://canary-user@storage.example.net/",
        "https://storage.example.net/?key=canary",
        "https://storage.example.net/#canary",
        "https://storage.example.net/a b",
        "https://storage.example.net/\u{7}x",
        // rCommander's own MCP server.
        "http://localhost:7411/",
        "https://127.0.0.1:7411/",
        "http://[::1]:7411/",
    ] {
        let refused = checked_address(typed, &[7411]).expect_err(typed);
        assert_eq!(refused.code(), "plugin_connection_address_invalid");
        assert!(!refused.to_string().contains("canary"), "{refused}");
    }
}

#[tokio::test]
async fn only_the_manifests_fields_are_taken() {
    let (_root, package) = package().await;
    let given = |fields: &[(&str, &str)]| -> BTreeMap<String, String> {
        let owned = |(key, value): &(&str, &str)| ((*key).to_owned(), (*value).to_owned());
        fields.iter().map(owned).collect()
    };
    let taken = checked_fields(
        &package.manifest,
        &given(&[("region", " eu-1 "), ("bucket", "")]),
    );
    assert_eq!(taken.expect("taken"), given(&[("region", "eu-1")]));
    let long = "x".repeat(MAX_FIELD_CHARS + 1);
    // The key names the field at the window; one that is not the form's is not repeated.
    for (bad, named) in [
        (given(&[("bucket", "b")]), "region"),
        (given(&[("region", " ")]), "region"),
        (given(&[("region", "eu-1"), ("secret_key", "canary")]), ""),
        (given(&[("region", "a\r\nb")]), "region"),
        (given(&[("region", long.as_str())]), "region"),
    ] {
        let refused = checked_fields(&package.manifest, &bad).expect_err("refused");
        assert_eq!(refused.code(), "plugin_connection_field_invalid");
        let PluginConnectionsError::FieldInvalid { key, .. } = &refused else {
            panic!("a field, got {refused:?}");
        };
        assert_eq!(key, named);
        assert!(!refused.to_string().contains("canary"), "{refused}");
    }
}

/// The form is the manifest's, its words the plugin's: on one line, the key where there are none.
#[tokio::test]
async fn the_form_has_the_plugins_words() {
    let (_root, package) = package().await;
    let texts = BTreeMap::from([
        (
            format!("{ID}.field.region"),
            "Region\nof the server".to_owned(),
        ),
        (format!("{ID}.field.region.help"), "Such as eu-1".to_owned()),
        (format!("{ID}.field.secret_key"), "Secret key".to_owned()),
    ]);
    let form = plugin_info(&package, &texts).expect("a form");
    assert_eq!((form.id.as_str(), form.scheme.as_str()), (ID, "teststore"));
    assert!(form.address.entered);
    let region = &form.fields[0];
    assert_eq!(region.label, "Region of the server");
    assert_eq!(region.help.as_deref(), Some("Such as eu-1"));
    assert_eq!(region.default.as_deref(), Some("us-east-1"));
    assert!(region.required && region.kind == ConnectionFieldKind::Text);
    assert_eq!(form.fields[1].label, "bucket");
    assert!(!form.fields[1].required);
    let slots: Vec<_> = form
        .slots
        .iter()
        .map(|slot| (slot.name.as_str(), slot.label.as_str(), slot.required))
        .collect();
    assert_eq!(
        slots,
        [
            ("access_key", "access_key", true),
            ("secret_key", "Secret key", true),
            ("session_token", "session_token", false),
        ]
    );
}

#[tokio::test]
async fn a_connection_says_why_it_is_not_ready() {
    let (_root, mut package) = package().await;
    let ready = PluginConnection {
        id: PluginConnectionId(1),
        folder_id: None,
        name: "Backups".to_owned(),
        plugin_id: ID.to_owned(),
        plugin_key: package.manifest.public_key.clone(),
        address: "https://storage.example.net/".to_owned(),
        fields: BTreeMap::new(),
        approved: true,
        signed_slots: Some(signed_slots(&package.manifest)),
        slots: vec!["access_key".to_owned(), "secret_key".to_owned()],
    };
    assert_eq!(unready(&ready, Some(&package)), None);
    assert_eq!(unready(&ready, None), Some("plugin_missing"));
    let mut changed = ready.clone();
    changed.plugin_key = "another".to_owned();
    assert_eq!(
        unready(&changed, Some(&package)),
        Some("plugin_key_changed")
    );
    let mut open = ready.clone();
    open.approved = false;
    assert_eq!(unready(&open, Some(&package)), Some("plugin_not_approved"));
    // What was kept for the signature then has to be so still; one approved without saying is not.
    let mut more = ready.clone();
    more.signed_slots = Some(vec!["access_key".to_owned(), "gone".to_owned()]);
    assert_eq!(unready(&more, Some(&package)), None, "asked for no longer");
    let mut unknown = ready.clone();
    unknown.signed_slots = None;
    assert_eq!(
        unready(&unknown, Some(&package)),
        Some("plugin_not_approved")
    );
    let sign = package.manifest.capabilities.declared.remove("sign");
    assert_eq!(unready(&ready, Some(&package)), Some("plugin_not_approved"));
    let declared = &mut package.manifest.capabilities.declared;
    declared.insert("sign".to_owned(), sign.expect("the test plugin signs"));
    let mut empty = ready.clone();
    empty.slots.pop();
    assert_eq!(
        unready(&empty, Some(&package)),
        Some("plugin_secret_missing")
    );
    package.enabled = false;
    assert_eq!(unready(&ready, Some(&package)), Some("plugin_disabled"));
}
