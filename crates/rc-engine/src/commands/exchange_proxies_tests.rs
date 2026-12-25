//! An export and its import keep the proxies and which connection uses which (RC-130-76); a
//! connection never comes in without the proxy its file names.

use rc_db::{SecretKind, SecretOwner};
use rc_vault::{ExposeSecret as _, FieldRef};

use crate::{
    Command, Connection, ConnectionDraft, ConnectionPatch, Engine, Outcome, Proxy, ProxyDraft,
    ProxyFields, ProxyId, ProxyKind, ProxyPatch, ProxySecret, SaveProxyRequest, SecretParam,
    commands::exchange_fixture::{
        EXPORT_PASSWORD, MASTER, create_vault, engine_in, export, import, report,
    },
    exchange::{ExchangeRow, ExportParts, RowStatus},
};

const CONNECTIONS: ExportParts = ExportParts {
    settings: false,
    connections: true,
    trust: false,
    hotlist: false,
};
const CANARY: &str = "canary-proxy-pw-5512";

/// The proxy `Office` at `host`, with a login when `password`.
async fn office(engine: &Engine, host: &str, password: bool) -> Proxy {
    let request = SaveProxyRequest {
        fields: ProxyFields::Create {
            proxy: ProxyDraft {
                name: "Office".to_owned(),
                kind: ProxyKind::Http,
                host: host.to_owned(),
                port: Some(3128),
                username: password.then(|| "me".to_owned()),
            },
        },
        password: password.then(|| ProxySecret::Set {
            value: SecretParam::from(CANARY),
        }),
    };
    match engine.dispatch(Command::SaveProxy(request)).await {
        Ok(Outcome::Proxy { proxy }) => proxy,
        other => panic!("a proxy: {other:?}"),
    }
}

/// An SSH connection `web` through `proxy`.
async fn web(engine: &Engine, proxy: Option<ProxyId>) -> Connection {
    let command = Command::CreateConnection {
        folder_id: None,
        connection: ConnectionDraft {
            username: Some("me".to_owned()),
            proxy_id: proxy,
            ..ConnectionDraft::new("web", "web.example.org")
        },
    };
    match engine.dispatch(command).await {
        Ok(Outcome::Connection { connection }) => connection,
        other => panic!("a connection: {other:?}"),
    }
}

async fn stored(engine: &Engine) -> (Vec<Proxy>, Vec<Connection>) {
    let tree = engine
        .db()
        .expect("db")
        .connection_tree()
        .await
        .expect("tree");
    (tree.proxies, tree.connections)
}

fn row<'a>(rows: &'a [ExchangeRow], start: &str) -> &'a ExchangeRow {
    rows.iter()
        .find(|row| row.key.starts_with(start))
        .expect("a row")
}

/// The export of `Office` and `web`, written to `path` by an engine in `dir`.
async fn exported(dir: &std::path::Path, path: &std::path::Path, secrets: bool) {
    let engine = engine_in(dir).await;
    create_vault(&engine).await;
    let proxy = office(&engine, "proxy.example.org", true).await;
    web(&engine, Some(proxy.id)).await;
    let password = secrets.then_some(EXPORT_PASSWORD);
    engine
        .dispatch(export(path, CONNECTIONS, password, secrets))
        .await
        .expect("exported");
}

#[tokio::test]
async fn a_proxy_travels_with_the_connections_on_it() {
    let source = tempfile::tempdir().expect("dir");
    let path = source.path().join("connections.rcexport");
    exported(source.path(), &path, true).await;
    let there = tempfile::tempdir().expect("dir");
    let other = engine_in(there.path()).await;
    create_vault(&other).await;
    report(&other, import(&path, Some(EXPORT_PASSWORD), false, None)).await;
    let (proxies, connections) = stored(&other).await;
    let [proxy] = proxies.as_slice() else {
        panic!("one proxy: {proxies:?}");
    };
    assert_eq!(
        (proxy.name.as_str(), proxy.kind, proxy.address().as_str()),
        ("Office", ProxyKind::Http, "proxy.example.org:3128")
    );
    assert!(proxy.has_password, "with secrets");
    assert_eq!(connections[0].proxy_id, Some(proxy.id));
    // A second import finds both as they are.
    let again = report(&other, import(&path, Some(EXPORT_PASSWORD), true, None)).await;
    assert_eq!(row(&again.rows, "proxy:office").status, RowStatus::Exists);
    assert_eq!(row(&again.rows, "connection:").status, RowStatus::Exists);
}

#[tokio::test]
async fn an_export_without_secrets_names_the_proxy_and_no_password() {
    let source = tempfile::tempdir().expect("dir");
    let path = source.path().join("connections.rcexport");
    exported(source.path(), &path, false).await;
    let text = std::fs::read_to_string(&path).expect("read");
    assert!(!text.contains(CANARY));
    assert!(!text.contains("\"proxy_id\""), "no id travels");
    let there = tempfile::tempdir().expect("dir");
    let other = engine_in(there.path()).await;
    report(&other, import(&path, None, false, None)).await;
    let (proxies, connections) = stored(&other).await;
    assert!(!proxies[0].has_password);
    assert_eq!(connections[0].proxy_id, Some(proxies[0].id));
}

/// Neither a file that lost its proxies nor a person who leaves the proxy out makes a direct
/// connection of one behind a proxy.
#[tokio::test]
async fn a_connection_without_its_proxy_does_not_come_in() {
    let source = tempfile::tempdir().expect("dir");
    let path = source.path().join("connections.rcexport");
    exported(source.path(), &path, false).await;
    let there = tempfile::tempdir().expect("dir");
    let other = engine_in(there.path()).await;
    let preview = report(&other, import(&path, None, true, None)).await;
    let key = row(&preview.rows, "connection:").key.clone();
    let done = report(&other, import(&path, None, false, Some(vec![key]))).await;
    let missing = RowStatus::Refused {
        code: "proxy_not_found".to_owned(),
    };
    assert_eq!(row(&done.rows, "connection:").status, missing);

    let mut json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&path).expect("read")).expect("json");
    json["content"]["connections"]
        .as_object_mut()
        .expect("the part")
        .remove("proxies");
    std::fs::write(&path, json.to_string()).expect("written");
    let done = report(&other, import(&path, None, false, None)).await;
    assert_eq!(row(&done.rows, "connection:").status, missing);
    assert!(stored(&other).await.1.is_empty());
}

#[tokio::test]
async fn a_changed_proxy_waits_for_the_person() {
    let source = tempfile::tempdir().expect("dir");
    let path = source.path().join("connections.rcexport");
    exported(source.path(), &path, false).await;
    let there = tempfile::tempdir().expect("dir");
    let other = engine_in(there.path()).await;
    create_vault(&other).await;
    let mine = office(&other, "mine.example.org", true).await;
    let preview = report(&other, import(&path, None, true, None)).await;
    let changed = row(&preview.rows, "proxy:office");
    assert_eq!(changed.status, RowStatus::Changed);
    assert_eq!(changed.warning.as_deref(), Some("proxy_password_dropped"));
    assert!(!changed.selected);
    report(&other, import(&path, None, false, None)).await;
    let (proxies, connections) = stored(&other).await;
    assert_eq!(proxies[0].host, "mine.example.org", "not ticked");
    assert_eq!(connections[0].proxy_id, Some(mine.id), "known by its name");
}

/// A file that names no proxy takes none away from a connection here.
#[tokio::test]
async fn a_file_without_a_proxy_leaves_the_one_here() {
    let dir = tempfile::tempdir().expect("dir");
    let path = dir.path().join("plain.rcexport");
    let engine = engine_in(dir.path()).await;
    let id = web(&engine, None).await.id;
    engine
        .dispatch(export(&path, CONNECTIONS, None, false))
        .await
        .expect("exported");
    let proxy = office(&engine, "proxy.example.org", false).await;
    let patch = ConnectionPatch {
        proxy_id: Some(proxy.id.0),
        ..ConnectionPatch::default()
    };
    engine
        .dispatch(Command::UpdateConnection { id, patch })
        .await
        .expect("chosen");
    let done = report(&engine, import(&path, None, false, None)).await;
    assert_eq!(row(&done.rows, "connection:").status, RowStatus::Exists);
    let (_, connections) = stored(&engine).await;
    assert_eq!(connections[0].proxy_id, Some(proxy.id));
}

/// A new master password seals a proxy's password again with the other secrets.
#[tokio::test]
async fn a_new_master_password_re_encrypts_the_proxies_too() {
    let dir = tempfile::tempdir().expect("dir");
    let engine = engine_in(dir.path()).await;
    create_vault(&engine).await;
    let proxy = office(&engine, "proxy.example.org", true).await;
    let sealed = async || {
        let db = engine.db().expect("db");
        db.stored_secret(SecretOwner::Proxy(proxy.id), SecretKind::Password)
            .await
            .expect("read")
            .expect("a password")
    };
    let before = sealed().await;
    engine
        .dispatch(Command::ChangeMasterPassword {
            current: SecretParam::from(MASTER),
            new: SecretParam::from("a new master password"),
        })
        .await
        .expect("changed");
    let after = sealed().await;
    assert_ne!(before, after);
    let row = proxy.id.to_string();
    let field = FieldRef::new("proxies", "password_enc", &row);
    let vault = engine.vault().expect("a vault");
    let opened = vault.decrypt_string(&field, &after).expect("opens");
    assert_eq!(opened.expose_secret(), CANARY);
}

/// The password stays with the server it was typed for: another address without one in the file
/// removes it, and the connect says so; another user or name alone does not.
#[tokio::test]
async fn another_address_without_a_password_removes_the_stored_one() {
    let source = tempfile::tempdir().expect("dir");
    let path = source.path().join("connections.rcexport");
    exported(source.path(), &path, false).await;
    for (host, kept) in [("mine.example.org", false), ("proxy.example.org", true)] {
        let there = tempfile::tempdir().expect("dir");
        let other = engine_in(there.path()).await;
        create_vault(&other).await;
        let mine = office(&other, host, true).await;
        let patch = ProxyPatch {
            username: Some("somebody".to_owned()),
            ..ProxyPatch::default()
        };
        other
            .dispatch(Command::SaveProxy(SaveProxyRequest {
                fields: ProxyFields::Update { id: mine.id, patch },
                password: None,
            }))
            .await
            .expect("another user");
        let preview = report(&other, import(&path, None, true, None)).await;
        let warning = if kept {
            "proxy_changed"
        } else {
            "proxy_password_dropped"
        };
        let changed = row(&preview.rows, "proxy:office");
        assert_eq!(changed.warning.as_deref(), Some(warning));
        let keys = preview.rows.iter().map(|row| row.key.clone()).collect();
        report(&other, import(&path, None, false, Some(keys))).await;
        let (proxies, connections) = stored(&other).await;
        assert_eq!(proxies[0].host, "proxy.example.org");
        assert_eq!(proxies[0].username.as_deref(), Some("me"));
        assert_eq!(proxies[0].has_password, kept);
        if !kept {
            let refused = other
                .dispatch(Command::ConnectSession {
                    id: connections[0].id,
                })
                .await
                .expect_err("no password");
            assert_eq!(refused.code(), "proxy_password_missing");
        }
    }
}
