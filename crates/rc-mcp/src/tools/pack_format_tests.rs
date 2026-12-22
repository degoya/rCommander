//! What MCP says about an installed packer plugin: `plugins_list` names what it claims, and
//! `archives_pack` answers its format as read, not written.

use rc_engine::Command;
use rc_plugin_host::test_support::{current_packer_component, packer_package, signing_key};
use serde_json::json;

use crate::test_support::{Built, Fixture, call, connect};

const ID: &str = "019d0000-0000-7000-8000-0000000000c1";

#[tokio::test]
async fn a_plugins_format_is_listed_and_not_packed() {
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

    let refused = call(&client, "archives_pack", arguments).await;
    assert_eq!(refused["code"], "unsupported", "{refused}");
    let text = refused["error"].as_str().unwrap_or_default();
    assert!(text.contains("packer plugin"), "{text}");
    assert!(!target.exists());
    let other = json!({ "sources": ["a.txt"], "format": "nope" });
    let unknown = call(&client, "archives_pack", other).await;
    assert_eq!(unknown["code"], "invalid_params", "{unknown}");

    let listed = call(&client, "plugins_list", json!({ "id": ID })).await;
    let plugin = &listed["plugins"][0];
    assert_eq!(plugin["kind"], json!("packer"));
    assert_eq!(plugin["permissions"]["extensions"], json!(["tst"]));
    assert_eq!(
        plugin["packer"],
        json!({ "format": "tst", "features": ["pack", "delete"] })
    );
}
