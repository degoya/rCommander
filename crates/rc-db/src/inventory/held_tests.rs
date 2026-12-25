//! A new address held back for the person (RC-130-84): the rest of the host is taken, what is
//! held is noted once and cleared by itself, and taken over exactly as it was seen.

use super::{HeldAddress, SeenAddress};
use crate::{
    Db, SecretKind,
    connections::{
        ConnectionDraft, ConnectionId, ConnectionKind, ConnectionPatch, DefaultView, EndpointRule,
    },
    inventory::{
        InventoryEntry, InventorySourceDraft, InventorySourceId, InventorySync, SyncStatus,
    },
};

const KEEP: EndpointRule = EndpointRule::KeepWhileSecretsHeld;

fn entry(id: &str, name: &str, address: &str) -> InventoryEntry {
    InventoryEntry {
        external_id: id.to_owned(),
        name: name.to_owned(),
        address: address.to_owned(),
        port: 22,
        kind: ConnectionKind::Ssh,
        default_view: DefaultView::Terminal,
        user: None,
        folder: Vec::new(),
        notes: None,
    }
}

async fn sync(
    db: &Db,
    source: InventorySourceId,
    entries: &[InventoryEntry],
    rule: EndpointRule,
) -> InventorySync {
    db.sync_inventory_with(source, entries, &[], false, rule)
        .await
        .expect("a sync")
}

/// A database with a source that lists `gate` (id 1) at `gate.lan`, and that connection.
async fn setup() -> (Db, InventorySourceId, ConnectionId) {
    let db = Db::open_in_memory().await.expect("open");
    let source = db
        .create_inventory_source(&InventorySourceDraft {
            name: "NetBox".to_owned(),
            plugin_id: "019d0000-0000-7000-8000-0000000000c1".to_owned(),
            address: "https://netbox.example.net/".to_owned(),
            folder_id: None,
        })
        .await
        .expect("a source");
    let first = sync(&db, source, &[entry("1", "gate", "gate.lan")], KEEP).await;
    let [SyncStatus::Created { id }] = first.statuses[..] else {
        panic!("created: {first:?}");
    };
    (db, source, id)
}

async fn store_secret(db: &Db, id: ConnectionId) {
    db.set_connection_secret(id, SecretKind::Password, Some(b"ciphertext".as_slice()))
        .await
        .expect("a stored secret");
}

/// `name` that connects through `jump`.
async fn behind(db: &Db, name: &str, jump: ConnectionId) -> ConnectionId {
    let draft = ConnectionDraft {
        jump_id: Some(jump),
        ..ConnectionDraft::new(name, "behind.lan")
    };
    let made = db.create_connection(None, &draft).await;
    made.expect("a connection").id
}

async fn held(db: &Db) -> Vec<HeldAddress> {
    db.held_addresses().await.expect("the held addresses")
}

async fn address(db: &Db, id: ConnectionId) -> (String, u16) {
    let stored = db.connection(id).await.expect("a connection");
    (stored.host, stored.port)
}

#[tokio::test]
async fn host_and_port_are_held_while_name_and_folder_are_taken() {
    let (db, source, id) = setup().await;
    store_secret(&db, id).await;
    let before = db.connection(id).await.expect("a connection");
    let mut moved = entry("1", "gate-new", "new.lan");
    moved.port = 2222;
    moved.folder = vec!["dc2".to_owned()];

    let done = sync(&db, source, &[moved], KEEP).await;
    assert_eq!(done.statuses, [SyncStatus::Updated { id }]);
    assert_eq!(done.held, ["gate-new"]);
    assert!(done.moves.is_empty());
    let after = db.connection(id).await.expect("a connection");
    assert_eq!((after.host.as_str(), after.port), ("gate.lan", 22));
    assert_eq!(after.name, "gate-new");
    assert_ne!(after.folder_id, before.folder_id);

    let waiting = held(&db).await;
    assert_eq!(waiting.len(), 1);
    assert_eq!(waiting[0].source, source);
    let shown = &waiting[0].address;
    assert_eq!((shown.connection, shown.name.as_str()), (id, "gate-new"));
    assert_eq!((shown.host.as_str(), shown.port), ("gate.lan", 22));
    assert_eq!((shown.new_host.as_str(), shown.new_port), ("new.lan", 2222));
    let sources = db.inventory_sources().await.expect("the sources");
    assert_eq!(sources[0].held, 1);
}

/// A host marked as gone that returns with another address is unmarked, its address held.
#[tokio::test]
async fn a_returning_host_is_unmarked_with_its_new_address_held() {
    let (db, source, id) = setup().await;
    store_secret(&db, id).await;
    sync(&db, source, &[], KEEP).await;
    let back = sync(&db, source, &[entry("1", "gate", "new.lan")], KEEP).await;
    assert_eq!(back.returned, [id]);
    assert_eq!(held(&db).await.len(), 1);
    let links = db.inventory_links().await.expect("links");
    assert_eq!(links[0].missing_since, None);
}

/// A jump host on the way to a stored secret, over two hops.
#[tokio::test]
async fn a_jump_host_on_the_way_to_a_secret_is_held() {
    let (db, source, id) = setup().await;
    let middle = behind(&db, "middle", id).await;
    let target = behind(&db, "target", middle).await;
    store_secret(&db, target).await;
    let done = sync(&db, source, &[entry("1", "gate", "new.lan")], KEEP).await;
    assert_eq!(done.statuses, [SyncStatus::Unchanged { id }]);
    assert_eq!((done.held.len(), done.newly_held), (1, 1));
    assert_eq!(address(&db, id).await, ("gate.lan".to_owned(), 22));
}

#[tokio::test]
async fn without_a_secret_the_address_is_taken() {
    let (db, source, id) = setup().await;
    behind(&db, "target", id).await;
    let done = sync(&db, source, &[entry("1", "gate", "new.lan")], KEEP).await;
    assert_eq!(done.statuses, [SyncStatus::Updated { id }]);
    assert!(done.held.is_empty());
    assert_eq!(done.moves.len(), 1);
    assert_eq!(done.moves[0].host, "gate.lan");
    assert_eq!(done.moves[0].new_host, "new.lan");
    assert_eq!(address(&db, id).await, ("new.lan".to_owned(), 22));
}

/// The same address is news once; another one is news again.
#[tokio::test]
async fn the_same_held_address_is_new_once() {
    let (db, source, id) = setup().await;
    store_secret(&db, id).await;
    let news = [entry("1", "gate", "new.lan")];
    let first = sync(&db, source, &news, KEEP).await;
    assert_eq!((first.newly_held, first.held_changed), (1, true));
    let since = held(&db).await[0].since.clone();
    let second = sync(&db, source, &news, KEEP).await;
    assert_eq!((second.held.len(), second.newly_held), (1, 0));
    assert!(!second.held_changed);
    assert_eq!(held(&db).await[0].since, since);
    let other = sync(&db, source, &[entry("1", "gate", "other.lan")], KEEP).await;
    assert_eq!(other.newly_held, 1);
    assert_eq!(held(&db).await[0].address.new_host, "other.lan");
}

/// What is held goes when the inventory names the stored address again, when the host leaves it,
/// when the person changes the address, takes it over by a sync of their own, or deletes the
/// source.
#[tokio::test]
async fn what_is_held_is_cleared() {
    let stored = [entry("1", "gate", "gate.lan")];
    let news = [entry("1", "gate", "new.lan")];
    for case in ["named again", "left", "changed", "synced", "source deleted"] {
        let (db, source, id) = setup().await;
        store_secret(&db, id).await;
        sync(&db, source, &news, KEEP).await;
        assert_eq!(held(&db).await.len(), 1, "{case}");
        let mut expected = "gate.lan";
        match case {
            "named again" => {
                let done = sync(&db, source, &stored, KEEP).await;
                assert_eq!(done.statuses, [SyncStatus::Unchanged { id }]);
                assert!(done.held_changed);
            }
            "left" => {
                sync(&db, source, &[], KEEP).await;
            }
            "changed" => {
                let patch = ConnectionPatch {
                    host: Some("mine.lan".to_owned()),
                    ..ConnectionPatch::default()
                };
                let changed = db.update_connection(id, &patch).await;
                changed.expect("the person's change");
                expected = "mine.lan";
            }
            "synced" => {
                sync(&db, source, &news, EndpointRule::Free).await;
                expected = "new.lan";
            }
            _ => {
                let deleted = db.delete_inventory_source(source).await;
                deleted.expect("deleted");
            }
        }
        assert!(held(&db).await.is_empty(), "{case}");
        assert_eq!(address(&db, id).await.0, expected, "{case}");
        // Nothing is left behind in the row either.
        let seen = SeenAddress {
            connection: id,
            host: "new.lan".to_owned(),
            port: 22,
        };
        let taken = db.take_over_addresses(&[seen]).await.expect("a write");
        assert!(taken.is_empty(), "{case}");
    }
}

/// A change of anything but the address keeps what is held.
#[tokio::test]
async fn a_renamed_connection_keeps_its_held_address() {
    let (db, source, id) = setup().await;
    store_secret(&db, id).await;
    sync(&db, source, &[entry("1", "gate", "new.lan")], KEEP).await;
    let patch = ConnectionPatch {
        name: Some("mine".to_owned()),
        host: Some("gate.lan".to_owned()),
        ..ConnectionPatch::default()
    };
    db.update_connection(id, &patch).await.expect("renamed");
    assert_eq!(held(&db).await.len(), 1);
}

#[tokio::test]
async fn a_preview_notes_nothing() {
    let (db, source, id) = setup().await;
    store_secret(&db, id).await;
    let news = [entry("1", "gate", "new.lan")];
    let planned = db
        .sync_inventory_with(source, &news, &[], true, KEEP)
        .await
        .expect("a preview");
    assert_eq!(planned.held, ["gate"]);
    assert!(held(&db).await.is_empty());
    let planned = db.sync_inventory(source, &news, &[], true).await;
    let planned = planned.expect("the person's preview");
    assert_eq!(planned.moves.len(), 1);
    assert_eq!(address(&db, id).await.0, "gate.lan");
}

/// Several at once; one whose held address changed since it was seen stays, the others go on.
#[tokio::test]
async fn addresses_are_taken_over_as_seen() {
    let (db, source, first) = setup().await;
    let list = |suffix: &str| {
        ["1", "2", "3"].map(|id| entry(id, &format!("host-{id}"), &format!("h{id}.{suffix}")))
    };
    let made = sync(&db, source, &list("old"), KEEP).await;
    let ids: Vec<ConnectionId> = made
        .statuses
        .iter()
        .filter_map(|status| match status {
            SyncStatus::Created { id } | SyncStatus::Updated { id } => Some(*id),
            _ => None,
        })
        .collect();
    assert_eq!((ids.len(), ids[0]), (3, first));
    for id in &ids {
        store_secret(&db, *id).await;
    }
    sync(&db, source, &list("new"), KEEP).await;
    let seen: Vec<SeenAddress> = held(&db).await.iter().map(SeenAddress::from).collect();
    assert_eq!(seen.len(), 3);

    // The inventory names another address for the second one after the person looked.
    let mut later = list("new");
    later[1].address = "h2.later".to_owned();
    sync(&db, source, &later, KEEP).await;
    let taken = db.take_over_addresses(&seen).await.expect("taken over");
    assert_eq!(taken, [ids[0], ids[2]]);
    assert_eq!(address(&db, ids[0]).await.0, "h1.new");
    assert_eq!(address(&db, ids[1]).await.0, "h2.old");
    assert_eq!(address(&db, ids[2]).await.0, "h3.new");
    let waiting = held(&db).await;
    assert_eq!(waiting.len(), 1);
    assert_eq!(waiting[0].address.new_host, "h2.later");

    // A port that differs is another address too.
    let mut other_port = SeenAddress::from(&waiting[0]);
    other_port.port = 23;
    let taken = db
        .take_over_addresses(&[other_port])
        .await
        .expect("a write");
    assert!(taken.is_empty());
    let done = sync(&db, source, &later, KEEP).await;
    assert_eq!(
        done.counts(),
        (0, 0, 3, 0),
        "what was taken over is in step"
    );
}

/// Migration 0040 keeps a connection filled at schema 39, with nothing held.
#[tokio::test]
async fn the_migration_keeps_the_connections() {
    use sqlx::{Connection as _, SqliteConnection, sqlite::SqliteConnectOptions};

    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("rcommander.db");
    let options = SqliteConnectOptions::new()
        .filename(&path)
        .create_if_missing(true)
        .foreign_keys(true);
    let mut old = SqliteConnection::connect_with(&options)
        .await
        .expect("connect");
    crate::MIGRATOR
        .run_to(39, &mut old)
        .await
        .expect("schema 39");
    sqlx::query(
        "INSERT INTO connections (id, name, kind, host, port, auth_method, password_enc, \
         import_source, import_key, inventory_missing_since) \
         VALUES (5, 'web', 'ssh', 'web.lan', 2222, 'password', x'010203', 'inventory:1', '17', \
         '2026-12-01T00:00:00.000Z')",
    )
    .execute(&mut old)
    .await
    .expect("a connection");
    old.close().await.expect("close");

    let db = Db::open(&path).await.expect("migrates");
    let id = ConnectionId(5);
    let kept = db.connection(id).await.expect("the connection");
    assert_eq!((kept.host.as_str(), kept.port), ("web.lan", 2222));
    assert!(kept.secrets.has_password);
    let links = db.inventory_links().await.expect("links");
    assert_eq!(links[0].external_id, "17");
    assert!(links[0].missing_since.is_some());
    assert!(held(&db).await.is_empty());
}
