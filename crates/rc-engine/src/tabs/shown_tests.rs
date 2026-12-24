//! The tabs of the last run whose place is a connection's or a plugin's (RC-130-14): the start
//! contacts nobody, loses none of them, and only the person's choice connects.

use std::{
    sync::{Arc, atomic::Ordering},
    time::{Duration, Instant},
};

use rc_db::{Db, StoredTab};
use rc_vfs::{BackendId, VfsPath};
use tempfile::TempDir;
use tokio::{net::TcpListener, sync::broadcast::error::TryRecvError};

use crate::{
    AuthMethod, Command, ConnectionDraft, ConnectionKind, DETAIL_TIMEOUT, Engine, EngineEvent,
    ListMode, Outcome, PanelId, PanelRequest, SortKey, SortOrder, TabId, TabView,
    plugins::tree_testing::{FULL, FakeTree, at, at_connection},
    tabs::requests::{SelectTabRequest, TabRequest},
    test_support,
};

const LEFT: PanelId = PanelId::Left;

fn row(position: i64, active: bool, path: &VfsPath) -> StoredTab {
    StoredTab {
        panel: "left".to_owned(),
        position,
        active,
        locked: false,
        location: serde_json::to_string(path).expect("encodes"),
        sort: serde_json::to_string(&SortOrder::default()).expect("encodes"),
        mode: serde_json::to_string(&ListMode::default()).expect("encodes"),
        title: None,
        file_filter: "null".to_owned(),
        history: Vec::new(),
    }
}

/// An engine on `root`, as a fresh start, with `db`.
async fn start(root: &TempDir, db: &Db) -> Engine {
    let engine = test_support::headless(root.path()).await;
    assert!(engine.attach_db(db.clone()));
    engine
}

/// A plugin connection as the manager stores it; its id.
async fn stored_connection(db: &Db) -> i64 {
    let draft = rc_db::PluginConnectionDraft {
        folder_id: None,
        name: "Backups".to_owned(),
        plugin_id: "01890000-0000-7000-8000-000000000001".to_owned(),
        plugin_key: "key".to_owned(),
        address: "https://backups.example.org".to_owned(),
        fields: std::collections::BTreeMap::new(),
        approved: true,
        signed_slots: None,
    };
    db.create_plugin_connection(&draft).await.expect("stored").0
}

fn select(tab: TabId) -> Command {
    Command::SelectTab(SelectTabRequest {
        panel: Some(LEFT),
        tab,
    })
}

fn paths(tabs: &[TabView]) -> Vec<VfsPath> {
    tabs.iter().map(|tab| tab.path.clone()).collect()
}

#[tokio::test]
async fn a_tab_in_a_plugins_own_tree_comes_back_in_its_folder() {
    let root = tempfile::tempdir().expect("temp dir");
    let db = Db::open_in_memory().await.expect("db");
    db.save_tabs(&[
        row(0, false, &VfsPath::local(root.path())),
        row(1, true, &at("/docs")),
        row(2, false, &at("/docs/gone")),
    ])
    .await
    .expect("stored");
    let engine = start(&root, &db).await;
    let fake = FakeTree::planted(&engine, FULL);
    fake.dir("/docs").file("/docs/a.txt", b"a");

    let relocated = engine.restore_tabs().await.expect("restored");
    assert_eq!(
        relocated.len(),
        1,
        "a folder that is gone gives way as ever"
    );
    let left = engine.panel(LEFT);
    assert_eq!(left.path, at("/docs"));
    assert_eq!(left.entries.len(), 1);
    assert!(!left.unconnected);
    let tabs = engine.tabs(LEFT);
    assert_eq!(tabs.len(), 3);
    assert!(tabs.iter().all(|tab| !tab.unconnected), "{tabs:?}");
}

/// The acceptance check: neither a server nor the vault is asked, and nothing is lost - not after
/// two starts either in which nobody opened the tabs.
#[tokio::test]
async fn tabs_of_connections_come_back_unopened_and_stay_after_two_restarts() {
    let root = tempfile::tempdir().expect("temp dir");
    let db = Db::open_in_memory().await.expect("db");
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let port = listener.local_addr().expect("address").port();
    let first = start(&root, &db).await;
    let mut servers = Vec::new();
    for kind in [ConnectionKind::Ftp, ConnectionKind::Ssh] {
        let draft = ConnectionDraft {
            kind,
            port: Some(i64::from(port)),
            username: Some("web".into()),
            auth_method: AuthMethod::Password,
            ..ConnectionDraft::new(format!("{kind:?}"), "127.0.0.1")
        };
        let create = Command::CreateConnection {
            folder_id: None,
            connection: draft,
        };
        match first.dispatch(create).await.expect("connection") {
            Outcome::Connection { connection } => servers.push(connection.id.0),
            other => panic!("a connection, got {other:?}"),
        }
    }
    let plugin = stored_connection(&db).await;
    let on = |backend: BackendId, path: &str| VfsPath {
        backend,
        path: path.into(),
    };
    let ftp = on(
        BackendId::Ftp {
            connection_id: servers[0],
        },
        "/srv/www",
    );
    let sftp = on(
        BackendId::Sftp {
            connection_id: servers[1],
            root: false,
        },
        "/etc",
    );
    let mut stored = vec![
        row(0, true, &ftp),
        row(1, false, &sftp),
        row(2, false, &at_connection(plugin, "/photos")),
        row(3, false, &VfsPath::local(root.path())),
    ];
    stored[0].title = Some("Website".to_owned());
    stored[1].locked = true;
    let by_size = SortOrder {
        key: SortKey::Size,
        descending: true,
    };
    stored[2].sort = serde_json::to_string(&by_size).expect("encodes");
    stored[2].mode = serde_json::to_string(&ListMode::Brief).expect("encodes");
    db.save_tabs(&stored).await.expect("stored");

    for _ in 0..2 {
        let engine = start(&root, &db).await;
        let mut events = engine.subscribe();
        let fake = FakeTree::connected(&engine, plugin, "Backups");
        assert_eq!(engine.restore_tabs().await.expect("restored"), Vec::new());

        let left = engine.panel(LEFT);
        assert_eq!(left.path, ftp);
        assert!(left.unconnected && left.entries.is_empty());
        let tabs = engine.tabs(LEFT);
        assert_eq!(tabs.len(), 4);
        assert_eq!(tabs[0].title, "Website");
        assert!(tabs[1].locked);
        let waiting: Vec<bool> = tabs.iter().map(|tab| tab.unconnected).collect();
        assert_eq!(waiting, [true, true, true, false]);

        // What reads by itself, or for an agent, connects nothing.
        let refresh = Command::Refresh { panel: Some(LEFT) };
        engine.dispatch(refresh).await.expect("left as it is");
        let hidden = Command::ToggleHidden { show: Some(true) };
        engine.dispatch(hidden).await.expect("the other panel's");
        assert!(engine.panel(LEFT).unconnected);
        assert!(engine.panel(LEFT).show_hidden);
        let listed = Command::ListDir {
            panel: Some(LEFT),
            path: None,
        };
        let refused = engine.dispatch(listed).await.expect_err("not connected");
        assert_eq!(refused.code(), "not_connected");
        for place in [&ftp, &at_connection(plugin, "/photos")] {
            let refused = engine
                .tree_children(place)
                .await
                .expect_err("not connected");
            assert_eq!(refused.code(), "not_connected");
        }

        assert!(fake.calls().is_empty(), "{:?}", fake.calls());
        assert_eq!(fake.opened.load(Ordering::SeqCst), 0);
        loop {
            match events.try_recv() {
                Ok(EngineEvent::SecretNeeded { .. }) => panic!("the start asks for a secret"),
                Ok(_) | Err(TryRecvError::Lagged(_)) => {}
                Err(_) => break,
            }
        }
        engine.save_tabs().await.expect("save");
        let mut saved = db.load_tabs().await.expect("read");
        saved.retain(|tab| tab.panel == "left");
        assert_eq!(saved, stored, "kept unchanged");
    }
    let contact = tokio::time::timeout(Duration::from_millis(100), listener.accept()).await;
    assert!(contact.is_err(), "a server was contacted");
}

#[tokio::test]
async fn choosing_the_tab_connects_it() {
    let root = tempfile::tempdir().expect("temp dir");
    let db = Db::open_in_memory().await.expect("db");
    let id = stored_connection(&db).await;
    let photos = at_connection(id, "/photos");
    db.save_tabs(&[
        row(0, true, &photos),
        row(1, false, &at_connection(id, "/")),
    ])
    .await
    .expect("stored");
    let engine = start(&root, &db).await;
    let fake = FakeTree::connected(&engine, id, "Backups");
    fake.dir("/photos").file("/photos/a.jpg", b"a");
    engine.restore_tabs().await.expect("restored");
    let shown = engine.tabs(LEFT)[0].id;

    engine.dispatch(select(shown)).await.expect("connected");
    let left = engine.panel(LEFT);
    assert_eq!((left.path.clone(), left.entries.len()), (photos, 1));
    assert!(!left.unconnected);
    // The other tab of the connection is open with it.
    assert!(engine.tabs(LEFT).iter().all(|tab| !tab.unconnected));
}

/// A connection that does not come about leaves the tab where it was.
#[tokio::test]
async fn a_tab_that_does_not_connect_waits_on() {
    let root = tempfile::tempdir().expect("temp dir");
    let db = Db::open_in_memory().await.expect("db");
    let engine = start(&root, &db).await;
    let draft = ConnectionDraft {
        kind: ConnectionKind::Ftp,
        username: Some("web".into()),
        auth_method: AuthMethod::Password,
        ..ConnectionDraft::new("web", "127.0.0.1")
    };
    let create = Command::CreateConnection {
        folder_id: None,
        connection: draft,
    };
    let Ok(Outcome::Connection { connection }) = engine.dispatch(create).await else {
        panic!("a connection");
    };
    let path = VfsPath {
        backend: BackendId::Ftp {
            connection_id: connection.id.0,
        },
        path: "/srv".into(),
    };
    db.save_tabs(&[row(0, true, &path)]).await.expect("stored");
    engine.restore_tabs().await.expect("restored");
    let shown = engine.tabs(LEFT)[0].id;
    // No password is stored and there is no vault.
    assert!(engine.dispatch(select(shown)).await.is_err());
    let left = engine.panel(LEFT);
    assert!(left.unconnected);
    assert_eq!(left.path, path);
}

/// Its neighbour closed, a tab is shown because it is next, not because anybody chose it.
#[tokio::test]
async fn closing_the_shown_tab_connects_no_neighbour() {
    let root = tempfile::tempdir().expect("temp dir");
    let db = Db::open_in_memory().await.expect("db");
    let id = stored_connection(&db).await;
    let photos = at_connection(id, "/photos");
    db.save_tabs(&[
        row(0, true, &VfsPath::local(root.path())),
        row(1, false, &photos),
    ])
    .await
    .expect("stored");
    let engine = start(&root, &db).await;
    let fake = FakeTree::connected(&engine, id, "Backups");
    engine.restore_tabs().await.expect("restored");
    let close = Command::CloseTab(TabRequest {
        panel: Some(LEFT),
        tab: None,
    });
    engine.dispatch(close).await.expect("closed");
    assert_eq!(paths(&engine.tabs(LEFT)), [photos]);
    assert!(engine.panel(LEFT).unconnected);
    assert!(fake.calls().is_empty());
}

/// A deleted connection's tab goes, and so does an unsaved quick connection's, whose number
/// means nothing in this run.
#[tokio::test]
async fn a_tab_of_a_connection_that_is_gone_is_dropped() {
    let root = tempfile::tempdir().expect("temp dir");
    let db = Db::open_in_memory().await.expect("db");
    let server = |connection_id: i64| VfsPath {
        backend: BackendId::Sftp {
            connection_id,
            root: false,
        },
        path: "/".into(),
    };
    db.save_tabs(&[
        row(0, true, &server(99)),
        row(1, false, &server(-1)),
        row(2, false, &at_connection(99, "/")),
        row(3, false, &VfsPath::local(root.path())),
    ])
    .await
    .expect("stored");
    let engine = start(&root, &db).await;
    engine.restore_tabs().await.expect("restored");
    let list = Command::ListTabs(PanelRequest { panel: Some(LEFT) });
    let tabs = test_support::expect_tabs(engine.dispatch(list).await.expect("listed"));
    assert_eq!(paths(&tabs), [VfsPath::local(root.path())]);
}

/// A plugin that hangs holds the start as long as a dead share does, whether a look or a listing
/// hangs, and its tabs wait instead of being lost.
#[tokio::test]
async fn a_plugin_that_does_not_answer_holds_the_start_only_briefly() {
    let root = tempfile::tempdir().expect("temp dir");
    let db = Db::open_in_memory().await.expect("db");
    let docs = at("/docs");
    let stored = [
        row(0, true, &docs),
        row(1, false, &at("/one")),
        row(2, false, &at("/two")),
    ];
    db.save_tabs(&stored).await.expect("stored");
    let engine = start(&root, &db).await;
    let fake: Arc<FakeTree> = FakeTree::planted(&engine, FULL);
    fake.silent.store(true, Ordering::SeqCst);

    let started = Instant::now();
    tokio::time::timeout(DETAIL_TIMEOUT * 3, engine.restore_tabs())
        .await
        .expect("the start does not hang")
        .expect("restored");
    assert!(
        started.elapsed() < DETAIL_TIMEOUT * 2,
        "one deadline for all: {:?}",
        started.elapsed()
    );
    let left = engine.panel(LEFT);
    assert!(left.unconnected);
    assert_eq!(left.path, docs);
    assert_eq!(engine.tabs(LEFT).len(), 3);
}
