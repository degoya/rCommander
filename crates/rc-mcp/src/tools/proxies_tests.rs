//! The proxy tools end to end over an in-process pipe (RC-130-76): what an agent may do with a
//! proxy, what asks, and that no password goes in or comes out.

use rc_engine::{
    Command, ConnectionDraft, Outcome, Proxy, ProxyDraft, ProxyFields, ProxySecret,
    SaveProxyRequest, SecretChange, SecretKind, SecretParam,
};
use serde_json::{Value, json};

use crate::test_support::{Built, Fixture, call, call_confirmed};

const PASSWORD: &str = "canary-mcp-proxy-37ab";

/// The proxy `office` with a password, as the person stores it.
async fn office(built: &Built) -> Proxy {
    let request = SaveProxyRequest {
        fields: ProxyFields::Create {
            proxy: ProxyDraft {
                name: "office".to_owned(),
                host: "proxy.example".to_owned(),
                username: Some("me".to_owned()),
                ..ProxyDraft::default()
            },
        },
        password: Some(ProxySecret::Set {
            value: SecretParam::from(PASSWORD),
        }),
    };
    match built.engine.dispatch(Command::SaveProxy(request)).await {
        Ok(Outcome::Proxy { proxy }) => proxy,
        other => panic!("a proxy: {other:?}"),
    }
}

#[tokio::test]
async fn an_agent_lists_and_renames_a_proxy_and_changes_nothing_else_of_it() {
    let built = Fixture::new()
        .with_created_vault()
        .with_codes()
        .build()
        .await;
    let id = office(&built).await.id.0;
    let agent = built.client().await;
    let listed = call(&agent, "connections_list", json!({})).await;
    assert_eq!(listed["proxies"][0]["name"], "office", "{listed}");
    assert_eq!(listed["proxies"][0]["has_password"], true);
    assert_eq!(listed["total"], 1);
    assert!(!listed.to_string().contains(PASSWORD));
    let renamed = json!({ "id": id, "name": "head office" });
    let renamed = call(&agent, "proxies_save", renamed).await;
    assert_eq!(renamed["name"], "head office", "{renamed}");
    for (field, value) in [
        ("host", json!("elsewhere.example")),
        ("port", json!(9)),
        ("kind", json!("http")),
        ("username", json!("root")),
    ] {
        let mut arguments = json!({ "id": id });
        arguments[field] = value;
        let refused = call(&agent, "proxies_save", arguments).await;
        assert_eq!(refused["code"], "gui_only", "{field}: {refused}");
    }
    let secret = json!({ "name": "x", "host": "x.example", "password": "agent-chosen" });
    let secret = call(&agent, "proxies_save", secret).await;
    assert_eq!(secret["code"], "secret_not_accepted", "{secret}");
}

#[tokio::test]
async fn a_new_address_asks_and_a_known_one_does_not() {
    let built = Fixture::new().with_codes().build().await;
    let agent = built.client().await;
    let new = json!({ "name": "lab", "host": "lab.example" });
    let asked = call(&agent, "proxies_save", new.clone()).await;
    assert_eq!(asked["confirmation_required"], true, "{asked}");
    assert!(asked.to_string().contains("proxy lab.example:1080"));
    let added = call_confirmed(&agent, "proxies_save", new).await;
    assert_eq!(added["kind"], "socks5", "{added}");
    let twin = json!({ "name": "twin", "host": "LAB.example", "port": 1080 });
    let twin = call(&agent, "proxies_save", twin).await;
    assert_eq!(twin["name"], "twin", "{twin}");
}

/// A connection that holds a secret changes its proxy as it changes its host: in the window.
#[tokio::test]
async fn an_agent_does_not_point_a_connection_with_a_secret_at_a_proxy() {
    let built = Fixture::new()
        .with_created_vault()
        .with_codes()
        .build()
        .await;
    let proxy = office(&built).await.id.0;
    let mut ids = Vec::new();
    for (name, secrets) in [
        (
            "secret",
            vec![SecretChange::Set {
                kind: SecretKind::Password,
                value: SecretParam::from("canary-web-password"),
            }],
        ),
        ("plain", Vec::new()),
    ] {
        let request = rc_engine::SaveConnectionRequest {
            fields: rc_engine::SaveFields::Create {
                folder_id: None,
                connection: ConnectionDraft::new(name, "web.example"),
            },
            secrets,
            login_script: None,
            favourite: None,
            credential: None,
        };
        let saved = built.engine.dispatch(Command::SaveConnection(request));
        let Ok(Outcome::Connection { connection }) = saved.await else {
            panic!("a connection");
        };
        ids.push(connection.id.0);
    }
    let agent = built.client().await;
    for tool in ["connections_save", "connections_update"] {
        let change = json!({ "id": ids[0], "proxy_id": proxy });
        let refused = call(&agent, tool, change).await;
        assert_eq!(refused["code"], "endpoint_change_needs_gui", "{refused}");
        let change = json!({ "id": ids[1], "proxy_id": proxy });
        let changed = call(&agent, tool, change).await;
        assert_eq!(changed["proxy_id"], json!(proxy), "{changed}");
    }
    // Behind a proxy the way is the person's, without a stored secret too.
    for tool in ["connections_save", "connections_update"] {
        for change in [
            json!({ "id": ids[1], "proxy_id": 0 }),
            json!({ "id": ids[1], "proxy_id": 0, "jump_id": ids[0] }),
        ] {
            let refused = call(&agent, tool, change).await;
            assert_eq!(refused["code"], "endpoint_change_needs_gui", "{refused}");
        }
    }

    // The one that uses it is named, and the proxy stays.
    let kept = call_confirmed(&agent, "proxies_delete", json!({ "id": proxy })).await;
    assert_eq!(kept["code"], "proxy_in_use", "{kept}");
    assert!(
        kept["error"]
            .as_str()
            .is_some_and(|text| text.contains("plain"))
    );
    // What runs over the connection is asked about with its proxy.
    let exec = json!({ "connection_id": ids[1], "command": "uptime" });
    let asked: Value = call(&agent, "ssh_exec", exec).await;
    assert!(
        asked
            .to_string()
            .contains("sftp://plain (web.example:22, via proxy proxy.example:1080)"),
        "{asked}"
    );
}
