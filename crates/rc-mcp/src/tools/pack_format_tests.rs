//! What MCP says about an installed packer plugin: `plugins_list` names what it claims, and
//! `archives_pack` takes its format - and no other name - to a job of the queue.

use std::time::Duration;

use rc_engine::{Command, PackFormat, settings::ASSOCIATIONS_KEY};
use rc_plugin_host::test_support::{current_packer_component, packer_package, signing_key};
use serde_json::json;

use super::{BUILT_IN, FormatArg};
use crate::test_support::{Built, Fixture, call, connect};

const ID: &str = "019d0000-0000-7000-8000-0000000000c1";

#[tokio::test]
async fn a_plugins_format_is_listed_and_taken() {
    let Built {
        root,
        engine,
        context,
        ..
    } = Fixture::new().build().await;
    std::fs::write(root.path().join("a.txt"), b"alpha").expect("write");
    let target = root.path().join("a.tst");
    let arguments = json!({ "sources": ["a.txt"], "target": target, "format": "tst" });
    let client = connect(&context).await;

    // No plugin names the format: an argument outside its list, as before.
    let unknown = call(&client, "archives_pack", arguments.clone()).await;
    assert_eq!(unknown["code"], "invalid_params", "{unknown}");

    assert!(engine.attach_plugins(root.path().join("data"), None));
    let package = root.path().join("tst.rcplug");
    let key = signing_key(7);
    let bytes = packer_package(ID, "author-v1", &key, &current_packer_component());
    std::fs::write(&package, &bytes).expect("write");
    engine
        .dispatch(Command::InstallPlugin {
            path: package.display().to_string(),
            fingerprint: Some(rc_plugin_host::key_fingerprint(&key.verifying_key())),
            digest: rc_plugin_host::sha256_hex(&bytes),
        })
        .await
        .expect("the window installs");

    // Its manifest does not name `level` (RC-130-05): said before a job is made.
    let mut levelled = arguments.clone();
    levelled["level"] = json!(9);
    let refused = call(&client, "archives_pack", levelled).await;
    assert_eq!(refused["code"], "packer_feature_missing", "{refused}");
    let text = refused["error"].as_str().unwrap_or_default();
    assert!(text.contains("level"), "{text}");
    assert!(engine.ops().jobs().is_empty());

    // This plugin says it packed and wrote nothing: the job finds out, and leaves nothing.
    let answer = call(&client, "archives_pack", arguments).await;
    let id = answer["id"]
        .as_u64()
        .unwrap_or_else(|| panic!("a job: {answer}"));
    let wait = engine.ops().wait(id);
    let done = tokio::time::timeout(Duration::from_secs(20), wait)
        .await
        .expect("in time")
        .expect("known");
    assert_eq!(done.failures.len(), 1, "{done:?}");
    assert_eq!(done.failures[0].code, "verify_failed");
    assert!(!target.exists());
    let other = json!({ "sources": ["a.txt"], "format": "nope" });
    let unknown = call(&client, "archives_pack", other).await;
    assert_eq!(unknown["code"], "invalid_params", "{unknown}");
    let text = unknown["error"].as_str().unwrap_or_default();
    assert!(text.contains("tar_zst, tst"), "what can be packed: {text}");

    // Its manifest does not name `modify`, and this is said before anything is written.
    let archive = root.path().join("there.tst");
    std::fs::write(&archive, b"an archive").expect("write");
    let adding = json!({ "sources": ["a.txt"], "target": archive });
    let refused = call(&client, "archives_add", adding).await;
    assert_eq!(refused["code"], "packer_feature_missing", "{refused}");
    assert_eq!(std::fs::read(&archive).expect("read"), b"an archive");

    let listed = call(&client, "plugins_list", json!({ "id": ID })).await;
    let plugin = &listed["plugins"][0];
    assert_eq!(plugin["kind"], json!("packer"));
    assert_eq!(plugin["permissions"]["extensions"], json!(["tst"]));
    assert_eq!(
        plugin["packer"],
        json!({ "format": "tst", "features": ["pack", "delete"] })
    );

    // The person takes the extension from the plugin (RC-130-06): no tool opens its archives, and
    // no tool gives it back.
    let there = json!({ "path": archive });
    let listed = call(&client, "archives_list", there.clone()).await;
    assert_eq!(listed["total"], json!(0), "{listed}");
    engine
        .set_protected_setting(ASSOCIATIONS_KEY, &json!("tst=no-packer"))
        .await
        .expect("the window stores");
    let refused = call(&client, "archives_list", there).await;
    assert_eq!(refused["code"], "not_an_archive", "{refused}");
    let set = json!({ "key": ASSOCIATIONS_KEY, "value": "" });
    let refused = call(&client, "settings_set", set).await;
    assert_eq!(refused["code"], "setting_protected", "{refused}");
}

#[test]
fn a_name_is_a_built_in_format_or_a_plugins() {
    for (name, format) in BUILT_IN {
        let arg: FormatArg = serde_json::from_value(json!(name)).expect(name);
        assert_eq!(PackFormat::from(arg), format);
    }
    assert_eq!(BUILT_IN.map(|(_, format)| format), PackFormat::ALL);
    let arg: FormatArg = serde_json::from_value(json!("cpio")).expect("a plugin's");
    assert!(matches!(
        PackFormat::from(arg),
        PackFormat::Plugin { format } if format.as_str() == "cpio"
    ));
    for name in ["", "x", "Zip", "../zip", "a name that is far too long"] {
        assert!(serde_json::from_value::<FormatArg>(json!(name)).is_err());
    }
}
