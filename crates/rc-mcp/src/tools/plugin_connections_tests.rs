//! The MCP boundary of the plugin connections (RC-130-09): listing reaches MCP without anything
//! that was entered, setting one up does not.

use rc_engine::{
    Command, SecretParam, inventory::InventorySecret, plugin_connections::PluginConnectionRequest,
};
use rc_plugin_host::{
    key_fingerprint,
    test_support::{connection_package, current_connection_component, signing_key},
};
use serde_json::json;

use crate::{
    RcMcpServer,
    coverage::{COVERAGE, Coverage},
    test_support::{Built, Fixture, call, connect},
};

const ID: &str = "019d0000-0000-7000-8000-0000000000e1";
const CANARY: &str = "canary-secret-77e1";

#[tokio::test]
async fn listing_reaches_mcp_and_setting_up_does_not() {
    let names = RcMcpServer::tool_names();
    let tools: Vec<&String> = names
        .iter()
        .filter(|name| name.starts_with("plugin_connections_"))
        .collect();
    assert_eq!(tools, vec!["plugin_connections_list"]);
    for (id, coverage) in COVERAGE
        .iter()
        .filter(|(id, _)| id.starts_with("plugin_connections."))
    {
        assert_eq!(
            matches!(coverage, Coverage::Covered(_)),
            *id == "plugin_connections.list",
            "{id}"
        );
    }

    let Built {
        root,
        engine,
        context,
        ..
    } = Fixture::new().with_created_vault().build().await;
    assert!(engine.attach_plugins(root.path().join("data"), None));
    let package = root.path().join("store.rcplug");
    let key = signing_key(9);
    let bytes = connection_package(ID, "store-v1", &key, &current_connection_component());
    std::fs::write(&package, &bytes).expect("write");
    engine
        .dispatch(Command::InstallPlugin {
            path: package.display().to_string(),
            fingerprint: Some(key_fingerprint(&key.verifying_key())),
            digest: rc_plugin_host::sha256_hex(&bytes),
        })
        .await
        .expect("the window installs");
    let request = PluginConnectionRequest {
        id: None,
        folder: None,
        plugin: ID.to_owned(),
        plugin_key: rc_plugin_host::public_key_base64(&key),
        name: "Backups".to_owned(),
        address: "https://storage.example.net/".to_owned(),
        fields: [("region".to_owned(), "canary-region".to_owned())].into(),
        seen: None,
        approve: true,
        secrets: vec![InventorySecret {
            slot: "access_key".to_owned(),
            value: SecretParam::from(CANARY),
        }],
        clear: Vec::new(),
    };
    let refused = engine
        .dispatch_mcp(Command::SavePluginConnection(request.clone()))
        .await
        .expect_err("GUI only");
    assert_eq!(refused.code(), "gui_only");
    engine
        .dispatch(Command::SavePluginConnection(request))
        .await
        .expect("the window saves");

    let client = connect(&context).await;
    let answer = call(&client, "plugin_connections_list", json!({})).await;
    let listed = &answer["connections"][0];
    assert_eq!(listed["name"], json!("Backups"), "{answer}");
    assert_eq!(listed["plugin_name"], json!("Test storage"));
    assert_eq!(listed["ready"], json!(false));
    assert_eq!(listed["reason"], json!("plugin_secret_missing"));
    let location = listed["location"].as_str().expect("a location");
    assert!(location.starts_with("teststore://"), "{answer}");
    assert_eq!(answer["plugins"][0]["scheme"], json!("teststore"));
    let text = answer.to_string();
    for entered in [
        CANARY,
        "canary-region",
        "storage.example.net",
        "access_key",
        "bucket",
    ] {
        assert!(!text.contains(entered), "{entered}: {answer}");
    }
    let refused = call(&client, "list_dir", json!({ "path": location })).await;
    assert_eq!(refused["code"], "plugin_secret_missing", "{refused}");
}
