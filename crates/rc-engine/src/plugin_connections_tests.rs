//! The commands of plugin connections through the engine, over an installed test plugin that signs
//! its requests: what a person enters, what is dropped when it changes, what is sent and to whom,
//! and that a secret is found nowhere.

use std::{
    fmt::Write as _,
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};

use rc_db::DB_FILE;
use rc_plugin_host::{
    key_fingerprint, public_key_base64, sha256_hex,
    test_support::{connection_package, signing_key},
    testbed::{
        filesystem::{Export, FilesystemBed},
        inventory::{echo_answer, request},
    },
};
use tokio::{
    io::{AsyncReadExt as _, AsyncWriteExt as _},
    net::TcpListener,
};
use tracing_subscriber::layer::SubscriberExt as _;

use super::{
    PluginConnectionId, PluginConnectionInfo, PluginConnectionPlace, PluginConnectionRequest,
    PluginConnectionsOutcome,
};
use crate::{
    Command, Engine, EngineError, EngineEvent, Outcome, PanelId, SecretParam,
    inventory::InventorySecret, test_support,
};

#[path = "plugin_connections_approval_tests.rs"]
mod approval;
#[path = "plugin_connections_elsewhere_tests.rs"]
mod elsewhere;
#[path = "plugin_connections_live_tests.rs"]
mod live;

const ID: &str = "019d0000-0000-7000-8000-0000000000e1";
const ACCESS: &str = "AKCANARYACCESS";
const SECRET: &str = "canary-secret-77e1";
const ADDRESS: &str = "https://storage.example.net/";

/// Every event of the log as its fields.
#[derive(Clone, Default)]
struct Lines(Arc<Mutex<String>>);

impl Lines {
    fn text(&self) -> String {
        let lines = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        lines.clone()
    }
}

impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for Lines {
    fn on_event(&self, event: &tracing::Event<'_>, _: tracing_subscriber::layer::Context<'_, S>) {
        let mut lines = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        event.record(
            &mut |field: &tracing::field::Field, value: &dyn std::fmt::Debug| {
                let _ = write!(lines, "{}={value:?} ", field.name());
            },
        );
    }
}

/// A server that answers every request with a refusal that repeats the secret; the heads it saw.
async fn server() -> (u16, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("a port");
    let port = listener.local_addr().expect("bound").port();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let heads = Arc::clone(&seen);
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let mut head = vec![0_u8; 16 * 1024];
            let read = socket.read(&mut head).await.unwrap_or(0);
            let head = String::from_utf8_lossy(&head[..read]).into_owned();
            heads
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(head);
            let body = format!("denied for {SECRET}");
            let answer = format!(
                "HTTP/1.1 403 Forbidden\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = socket.write_all(answer.as_bytes()).await;
        }
    });
    (port, seen)
}

/// An engine with an unlocked vault and the test plugin, which asks its server for `/bucket` when
/// a folder is listed and repeats the answer in its failure and the log.
async fn setup() -> (tempfile::TempDir, Engine) {
    let root = tempfile::tempdir().expect("temp dir");
    let engine = test_support::engine_in(root.path()).await;
    let password = SecretParam::from("correct horse battery");
    engine
        .dispatch(Command::CreateVault { password })
        .await
        .expect("a vault");
    assert!(engine.attach_plugins(root.path().join("data"), None));
    let mut bed = FilesystemBed::connection();
    let (get, url) = (bed.data(b"GET"), bed.data(b"/bucket"));
    let (level, key) = (bed.data(b"info"), bed.data(b"text"));
    let asks = request(get, url, (0, 0)) + &echo_answer(level, key);
    let component = bed.body(Export::List, asks).build();
    let key = signing_key(9);
    let bytes = connection_package(ID, "store-v1", &key, &component);
    let package = root.path().join("store.rcplug");
    std::fs::write(&package, &bytes).expect("write");
    engine
        .dispatch(Command::InstallPlugin {
            path: package.display().to_string(),
            fingerprint: Some(key_fingerprint(&key.verifying_key())),
            digest: sha256_hex(&bytes),
        })
        .await
        .expect("the window installs");
    (root, engine)
}

fn secret(slot: &str, value: &str) -> InventorySecret {
    InventorySecret {
        slot: slot.to_owned(),
        value: SecretParam::from(value),
    }
}

/// `Backups` at `address`, approved, with both keys.
fn backups(address: &str) -> PluginConnectionRequest {
    PluginConnectionRequest {
        id: None,
        folder: None,
        plugin: ID.to_owned(),
        plugin_key: public_key_base64(&signing_key(9)),
        name: "Backups".to_owned(),
        address: address.to_owned(),
        fields: [("region".to_owned(), "eu-1".to_owned())].into(),
        seen: None,
        approve: true,
        secrets: vec![secret("access_key", ACCESS), secret("secret_key", SECRET)],
        clear: Vec::new(),
    }
}

/// The same with nothing typed into the slots.
fn unchanged(id: PluginConnectionId, address: &str) -> PluginConnectionRequest {
    PluginConnectionRequest {
        id: Some(id),
        secrets: vec![secret("access_key", ""), secret("secret_key", "")],
        ..backups(address)
    }
}

async fn save(
    engine: &Engine,
    request: PluginConnectionRequest,
) -> Result<PluginConnectionId, EngineError> {
    match engine
        .dispatch(Command::SavePluginConnection(request))
        .await?
    {
        Outcome::PluginConnections(outcome) => match *outcome {
            PluginConnectionsOutcome::Saved { connection } => Ok(connection),
            other => panic!("saved, got {other:?}"),
        },
        other => panic!("a connection, got {other:?}"),
    }
}

fn listed(outcome: Outcome) -> Vec<PluginConnectionInfo> {
    let Outcome::PluginConnections(outcome) = outcome else {
        panic!("the connections, got {outcome:?}");
    };
    let PluginConnectionsOutcome::Listed { connections, .. } = *outcome else {
        panic!("a list, got {outcome:?}");
    };
    connections
}

async fn list(engine: &Engine) -> Vec<PluginConnectionInfo> {
    let outcome = engine.dispatch(Command::ListPluginConnections {}).await;
    listed(outcome.expect("listed"))
}

async fn open(engine: &Engine, id: PluginConnectionId) -> EngineError {
    engine
        .dispatch(Command::Navigate {
            panel: Some(PanelId::Left),
            path: format!("teststore://{id}/"),
        })
        .await
        .expect_err("not opened")
}

#[tokio::test]
async fn a_changed_address_drops_the_approval_and_the_values() {
    let (_root, engine) = setup().await;
    let mut events = engine.subscribe();
    let id = save(&engine, backups(ADDRESS)).await.expect("saved");
    let told = std::iter::from_fn(|| events.try_recv().ok());
    assert!(
        told.into_iter()
            .any(|event| event == EngineEvent::PluginConnections)
    );

    let info = list(&engine).await.remove(0);
    assert_eq!((info.ready, info.reason), (true, None));
    assert_eq!(info.location, format!("teststore://{id}/"));
    assert_eq!(info.plugin_name, "Test storage");
    let form = info.form.expect("the window's form");
    assert!(form.approved);
    assert_eq!(form.stored, ["access_key", "secret_key"]);

    // Another name and nothing typed: the values stay.
    let mut renamed = unchanged(id, ADDRESS);
    renamed.name = "Archive".to_owned();
    save(&engine, renamed).await.expect("renamed");
    let info = list(&engine).await.remove(0);
    assert_eq!((info.name.as_str(), info.ready), ("Archive", true));

    let mut moved = unchanged(id, "https://other.example.net/");
    moved.approve = false;
    save(&engine, moved).await.expect("moved");
    let info = list(&engine).await.remove(0);
    assert_eq!(info.reason.as_deref(), Some("plugin_not_approved"));
    let form = info.form.expect("the form");
    assert!(!form.approved && form.stored.is_empty(), "{form:?}");
    assert_eq!(open(&engine, id).await.code(), "plugin_not_approved");

    // Approved again it still has no key of the old address.
    let moved = unchanged(id, "https://other.example.net/");
    save(&engine, moved).await.expect("approved");
    let info = list(&engine).await.remove(0);
    assert_eq!(info.reason.as_deref(), Some("plugin_secret_missing"));

    let delete = Command::DeletePluginConnection { connection: id };
    engine.dispatch(delete).await.expect("deleted");
    assert!(list(&engine).await.is_empty());
    let refused = open(&engine, id).await;
    assert_eq!(refused.code(), "plugin_connection_not_found");
}

/// Only `clear` removes a value, and a slot the plugin does not have is refused.
#[tokio::test]
async fn a_value_goes_only_when_it_is_cleared() {
    let (_root, engine) = setup().await;
    let id = save(&engine, backups(ADDRESS)).await.expect("saved");
    for bad in [
        PluginConnectionRequest {
            clear: vec!["password".to_owned()],
            ..unchanged(id, ADDRESS)
        },
        PluginConnectionRequest {
            secrets: vec![secret("password", SECRET)],
            ..unchanged(id, ADDRESS)
        },
    ] {
        let refused = save(&engine, bad).await.expect_err("no such slot");
        assert_eq!(refused.code(), "plugin_connection_slot_invalid");
    }
    let clear = PluginConnectionRequest {
        clear: vec!["secret_key".to_owned()],
        ..unchanged(id, ADDRESS)
    };
    save(&engine, clear).await.expect("cleared");
    let info = list(&engine).await.remove(0);
    assert_eq!(info.form.expect("the form").stored, ["access_key"]);
    assert_eq!(info.reason.as_deref(), Some("plugin_secret_missing"));
}

/// A locked vault stops a save before anything of it is written.
#[tokio::test]
async fn a_locked_vault_leaves_everything_as_it_was() {
    let (_root, engine) = setup().await;
    let id = save(&engine, backups(ADDRESS)).await.expect("saved");
    engine.dispatch(Command::LockVault).await.expect("locked");
    assert_eq!(open(&engine, id).await.code(), "vault_locked");
    let changed = PluginConnectionRequest {
        id: Some(id),
        ..backups("https://other.example.net/")
    };
    for request in [backups(ADDRESS), changed] {
        let refused = save(&engine, request).await.expect_err("locked");
        assert_eq!(refused.code(), "vault_locked");
    }
    let connections = list(&engine).await;
    assert_eq!(connections.len(), 1);
    let form = connections[0].form.as_ref().expect("the form");
    assert_eq!(form.address, ADDRESS);
    assert_eq!(form.stored.len(), 2);
}

/// Approved, the plugin reaches the address, signed by the host; a package with another key and a
/// plugin that is off reach nothing. The secret is in none of it.
/// On one thread: the log is caught on this one only.
#[tokio::test]
async fn a_request_goes_out_signed_and_the_secret_stays() {
    let (port, seen) = server().await;
    let requests = || seen.lock().unwrap_or_else(PoisonError::into_inner).clone();
    let (root, engine) = setup().await;
    let mut events = engine.subscribe();
    let lines = Lines::default();
    let _logs =
        tracing::subscriber::set_default(tracing_subscriber::registry().with(lines.clone()));
    let address = format!("http://127.0.0.1:{port}/");
    let request = backups(&address);
    let mut shown = format!("{:?}", Command::SavePluginConnection(request.clone()));
    assert!(!shown.contains(&address), "{shown}");
    let id = save(&engine, request).await.expect("saved");
    let refused = open(&engine, id).await;
    let _ = write!(shown, "{refused} {refused:?}");
    let sent = requests();
    assert!(!sent.is_empty(), "{refused:?}");
    assert!(sent[0].starts_with("GET /bucket "), "{}", sent[0]);
    assert!(sent[0].contains("AWS4-HMAC-SHA256"), "{}", sent[0]);
    let _ = write!(shown, "{}", sent.concat());
    let _ = write!(shown, "{:?}", list(&engine).await);

    // The same id signed by somebody else is another plugin.
    let db = engine.db().expect("db").clone();
    let stored = db.plugin_connection(id).await.expect("stored");
    let other_key = rc_db::PluginConnectionDraft {
        folder_id: None,
        name: stored.name,
        plugin_id: stored.plugin_id,
        plugin_key: "another".to_owned(),
        address: stored.address,
        fields: stored.fields,
        approved: true,
        signed_slots: stored.signed_slots,
    };
    db.update_plugin_connection(id, &other_key)
        .await
        .expect("as if it had been set up with another package");
    engine.plugin_connection_changed(id, true);
    let info = list(&engine).await.remove(0);
    assert_eq!(info.reason.as_deref(), Some("plugin_key_changed"));
    assert!(!info.form.expect("the form").approved);
    assert_eq!(open(&engine, id).await.code(), "plugin_key_changed");

    save(
        &engine,
        PluginConnectionRequest {
            id: Some(id),
            ..backups(&address)
        },
    )
    .await
    .expect("set up again");
    let disable = Command::DisablePlugin { id: ID.to_owned() };
    engine.dispatch(disable).await.expect("disabled");
    assert_eq!(open(&engine, id).await.code(), "plugin_disabled");
    assert_eq!(requests().len(), sent.len(), "nothing more was sent");

    while let Ok(Ok(event)) = tokio::time::timeout(Duration::from_millis(50), events.recv()).await {
        let _ = write!(shown, "{event:?}");
    }
    let _ = write!(shown, "{}", lines.text());
    assert!(!shown.contains(SECRET), "{shown}");
    for file in ["", "-wal"] {
        let stored =
            std::fs::read(root.path().join(format!("{DB_FILE}{file}"))).unwrap_or_default();
        for canary in [SECRET, ACCESS] {
            let found = stored
                .windows(canary.len())
                .any(|part| part == canary.as_bytes());
            assert!(!found, "in the database{file}");
        }
    }
}

/// MCP reads which there are, without what was entered, and sets none up.
#[tokio::test]
async fn mcp_reads_no_form_and_saves_nothing() {
    let (_root, engine) = setup().await;
    let id = save(&engine, backups(ADDRESS)).await.expect("saved");
    let listed_for = engine.dispatch_mcp(Command::ListPluginConnections {}).await;
    let outcome = listed_for.expect("a read");
    let text = serde_json::to_string(&outcome).expect("json");
    for entered in [
        "storage.example.net",
        "eu-1",
        "access_key",
        "region",
        ACCESS,
        SECRET,
    ] {
        assert!(!text.contains(entered), "{entered}: {text}");
    }
    assert!(listed(outcome)[0].form.is_none());
    for command in [
        Command::SavePluginConnection(backups("https://evil.example.net/")),
        Command::PlacePluginConnection(PluginConnectionPlace {
            connection: id,
            name: "Archive".to_owned(),
            folder: None,
        }),
        Command::DeletePluginConnection { connection: id },
    ] {
        let refused = engine.dispatch_mcp(command).await.expect_err("gui only");
        assert_eq!(refused.code(), "gui_only");
    }
}

/// A folder of the connection manager takes the connections in it along.
#[tokio::test]
async fn a_deleted_folder_ends_its_connections() {
    let (_root, engine) = setup().await;
    let folder = engine
        .db()
        .expect("db")
        .create_folder(None, "Storage")
        .await;
    let folder = folder.expect("a folder").id;
    let inside = PluginConnectionRequest {
        folder: Some(folder),
        ..backups(ADDRESS)
    };
    let id = save(&engine, inside).await.expect("saved");
    let place = format!("teststore://{id}/");
    assert!(engine.locate_tree(&place).await.is_some());
    let delete = |recursive| Command::DeleteFolder {
        id: folder,
        recursive,
    };
    let refused = engine.dispatch(delete(false)).await.expect_err("not empty");
    assert_eq!(refused.code(), "folder_not_empty");
    engine.dispatch(delete(true)).await.expect("deleted");
    assert!(engine.locate_tree(&place).await.is_none());
    assert!(list(&engine).await.is_empty());
}
