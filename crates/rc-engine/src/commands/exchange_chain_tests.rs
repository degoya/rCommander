//! A connection whose way goes out through a proxy comes in with the whole of it or not at all
//! (RC-130-76): here `target` through `inner` through `bastion` through the proxy `Office`.

use std::path::Path;

use crate::{
    Command, Connection, ConnectionDraft, ConnectionId, ConnectionPatch, Engine, Outcome,
    ProxyDraft, ProxyFields, ProxyId, SaveProxyRequest, SecretKind, SecretSourceRef,
    commands::exchange_fixture::{engine_in, export, import, report},
    exchange::{ExchangeReport, ExchangeRow, ExportParts, RowStatus},
};

const CONNECTIONS: ExportParts = ExportParts {
    settings: false,
    connections: true,
    trust: false,
    hotlist: false,
};

async fn create(engine: &Engine, name: &str) -> ConnectionId {
    let draft = ConnectionDraft {
        username: Some("me".to_owned()),
        ..ConnectionDraft::new(name, format!("{name}.example.org"))
    };
    let command = Command::CreateConnection {
        folder_id: None,
        connection: draft,
    };
    match engine.dispatch(command).await {
        Ok(Outcome::Connection { connection }) => connection.id,
        other => panic!("a connection: {other:?}"),
    }
}

async fn change(engine: &Engine, id: ConnectionId, patch: ConnectionPatch) {
    engine
        .dispatch(Command::UpdateConnection { id, patch })
        .await
        .expect("changed");
}

fn behind(jump: ConnectionId) -> ConnectionPatch {
    ConnectionPatch {
        jump_id: Some(jump.0),
        ..ConnectionPatch::default()
    }
}

async fn office(engine: &Engine) -> ProxyId {
    let request = SaveProxyRequest {
        fields: ProxyFields::Create {
            proxy: ProxyDraft {
                name: "Office".to_owned(),
                host: "proxy.example.org".to_owned(),
                ..ProxyDraft::default()
            },
        },
        password: None,
    };
    match engine.dispatch(Command::SaveProxy(request)).await {
        Ok(Outcome::Proxy { proxy }) => proxy.id,
        other => panic!("a proxy: {other:?}"),
    }
}

async fn write(engine: &Engine, path: &Path) {
    engine
        .dispatch(export(path, CONNECTIONS, None, false))
        .await
        .expect("exported");
}

/// Puts `target` behind `inner` and `bastion`, which come after it in the file; `bastion`'s id.
async fn chain(engine: &Engine, target: ConnectionId) -> ConnectionId {
    let inner = create(engine, "inner").await;
    let bastion = create(engine, "bastion").await;
    change(engine, inner, behind(bastion)).await;
    change(engine, target, behind(inner)).await;
    bastion
}

/// The whole chain, exported to `path` by an engine in `dir`; with `sources`, `bastion` takes
/// its password from a source.
async fn exported(dir: &Path, path: &Path, sources: bool) {
    let engine = engine_in(dir).await;
    let target = create(&engine, "target").await;
    let bastion = chain(&engine, target).await;
    let through = ConnectionPatch {
        proxy_id: Some(office(&engine).await.0),
        ..ConnectionPatch::default()
    };
    change(&engine, bastion, through).await;
    if sources {
        let reference = SecretSourceRef {
            connection_id: bastion,
            kind: SecretKind::Password,
            source: "plugin:019d0000-0000-7000-8000-0000000000b1".to_owned(),
            entry_id: "7c17".to_owned(),
            entry_label: "bastion".to_owned(),
        };
        let db = engine.db().expect("db");
        db.set_secret_source(&reference).await.expect("a source");
    }
    write(&engine, path).await;
}

async fn here(engine: &Engine) -> Vec<Connection> {
    let db = engine.db().expect("db");
    db.connection_tree().await.expect("tree").connections
}

fn named<'a>(connections: &'a [Connection], name: &str) -> &'a Connection {
    connections
        .iter()
        .find(|connection| connection.name == name)
        .expect("a connection")
}

fn row<'a>(report: &'a ExchangeReport, name: &str) -> &'a ExchangeRow {
    report
        .rows
        .iter()
        .find(|row| row.name == name)
        .expect("a row")
}

/// The keys of every row but those of `without`.
fn keys(report: &ExchangeReport, without: &[&str]) -> Option<Vec<String>> {
    let kept = report
        .rows
        .iter()
        .filter(|row| !without.contains(&row.name.as_str()));
    Some(kept.map(|row| row.key.clone()).collect())
}

fn refused(code: &str) -> RowStatus {
    RowStatus::Refused {
        code: code.to_owned(),
    }
}

#[tokio::test]
async fn a_chain_through_a_proxy_comes_in_whole() {
    let source = tempfile::tempdir().expect("dir");
    let path = source.path().join("chain.rcexport");
    exported(source.path(), &path, false).await;
    let there = tempfile::tempdir().expect("dir");
    let other = engine_in(there.path()).await;
    let preview = report(&other, import(&path, None, true, None)).await;
    assert!(
        preview
            .rows
            .iter()
            .all(|row| row.selected && row.warning.is_none()),
        "{:?}",
        preview.rows
    );
    let done = report(&other, import(&path, None, false, None)).await;
    let names: Vec<&str> = done.rows.iter().map(|row| row.name.as_str()).collect();
    assert_eq!(
        names,
        ["Office", "target", "inner", "bastion"],
        "the rows stand as the file has them"
    );
    let stored = here(&other).await;
    let bastion = named(&stored, "bastion");
    let inner = named(&stored, "inner");
    assert!(bastion.proxy_id.is_some());
    assert_eq!(inner.jump_id, Some(bastion.id));
    assert_eq!(named(&stored, "target").jump_id, Some(inner.id));
    let again = report(&other, import(&path, None, true, None)).await;
    assert!(
        again.rows.iter().all(|row| row.status == RowStatus::Exists),
        "{:?}",
        again.rows
    );
}

#[tokio::test]
async fn without_the_proxy_nothing_behind_it_comes_in() {
    let source = tempfile::tempdir().expect("dir");
    let path = source.path().join("chain.rcexport");
    exported(source.path(), &path, false).await;
    let there = tempfile::tempdir().expect("dir");
    let other = engine_in(there.path()).await;
    let all = report(&other, import(&path, None, true, None)).await;
    let ticks = keys(&all, &["Office"]);
    let preview = report(&other, import(&path, None, true, ticks.clone())).await;
    let done = report(&other, import(&path, None, false, ticks)).await;
    for name in ["bastion", "inner", "target"] {
        let row_then = row(&preview, name);
        assert_eq!(row_then.warning.as_deref(), Some("way_not_chosen"));
        assert!(!row_then.selected, "{name}");
        assert_eq!(row(&done, name).status, refused("proxy_not_found"));
    }
    assert!(here(&other).await.is_empty());
}

#[tokio::test]
async fn without_a_jump_host_nothing_behind_it_comes_in() {
    let source = tempfile::tempdir().expect("dir");
    let path = source.path().join("chain.rcexport");
    exported(source.path(), &path, false).await;
    let there = tempfile::tempdir().expect("dir");
    let other = engine_in(there.path()).await;
    let all = report(&other, import(&path, None, true, None)).await;
    let ticks = keys(&all, &["bastion"]);
    let preview = report(&other, import(&path, None, true, ticks.clone())).await;
    let done = report(&other, import(&path, None, false, ticks)).await;
    for name in ["inner", "target"] {
        let row_then = row(&preview, name);
        assert_eq!(row_then.warning.as_deref(), Some("way_not_chosen"));
        assert!(!row_then.selected, "{name}");
        assert_eq!(row(&done, name).status, refused("jump_host_not_imported"));
    }
    assert!(here(&other).await.is_empty());

    // Only the last of the chain left out: the ones in front come in.
    let done = report(&other, import(&path, None, false, keys(&all, &["inner"]))).await;
    assert_eq!(
        row(&done, "target").status,
        refused("jump_host_not_imported")
    );
    assert_eq!(row(&done, "bastion").status, RowStatus::Created);
    assert_eq!(here(&other).await.len(), 1);
}

/// A jump host that waits for the person's tick holds back those behind it, which stay to be
/// ticked with it.
#[tokio::test]
async fn a_jump_host_with_a_secret_source_holds_the_chain_back() {
    let source = tempfile::tempdir().expect("dir");
    let path = source.path().join("chain.rcexport");
    exported(source.path(), &path, true).await;
    let there = tempfile::tempdir().expect("dir");
    let other = engine_in(there.path()).await;
    let preview = report(&other, import(&path, None, true, None)).await;
    let bastion = row(&preview, "bastion");
    assert_eq!(bastion.warning.as_deref(), Some("secret_sources"));
    assert!(!bastion.selected);
    for name in ["inner", "target"] {
        let row_then = row(&preview, name);
        assert_eq!(row_then.status, RowStatus::New, "a person can tick it");
        assert_eq!(row_then.warning.as_deref(), Some("way_not_chosen"));
        assert!(!row_then.selected, "{name}");
    }
    let done = report(&other, import(&path, None, false, None)).await;
    for name in ["inner", "target"] {
        assert_eq!(row(&done, name).status, refused("jump_host_not_imported"));
    }
    assert!(here(&other).await.is_empty());
    report(&other, import(&path, None, false, keys(&preview, &[]))).await;
    let stored = here(&other).await;
    assert_eq!(stored.len(), 3);
    assert_eq!(
        named(&stored, "target").jump_id,
        Some(named(&stored, "inner").id)
    );
}

#[tokio::test]
async fn a_stored_connection_is_not_changed_without_its_way() {
    let source = tempfile::tempdir().expect("dir");
    let first = source.path().join("first.rcexport");
    let second = source.path().join("second.rcexport");
    let engine = engine_in(source.path()).await;
    let target = create(&engine, "target").await;
    write(&engine, &first).await;
    let bastion = chain(&engine, target).await;
    let through = ConnectionPatch {
        proxy_id: Some(office(&engine).await.0),
        ..ConnectionPatch::default()
    };
    change(&engine, bastion, through).await;
    let moved = ConnectionPatch {
        host: Some("moved.example.org".to_owned()),
        ..ConnectionPatch::default()
    };
    change(&engine, target, moved).await;
    write(&engine, &second).await;

    let there = tempfile::tempdir().expect("dir");
    let other = engine_in(there.path()).await;
    report(&other, import(&first, None, false, None)).await;
    let preview = report(&other, import(&second, None, true, None)).await;
    let ticks = keys(&preview, &["Office", "inner", "bastion"]);
    let done = report(&other, import(&second, None, false, ticks)).await;
    assert_eq!(row(&done, "target").status, refused("proxy_not_found"));
    let stored = here(&other).await;
    assert_eq!(named(&stored, "target").host, "target.example.org");

    let done = report(&other, import(&second, None, false, keys(&preview, &[]))).await;
    assert_eq!(row(&done, "target").status, RowStatus::Updated);
    let stored = here(&other).await;
    let target = named(&stored, "target");
    assert_eq!(target.host, "moved.example.org");
    assert_eq!(target.jump_id, Some(named(&stored, "inner").id));
}

/// Without a proxy in front it is as before: the connection comes in and the row says what is
/// missing.
#[tokio::test]
async fn a_chain_without_a_proxy_comes_in_without_its_jump_host() {
    let source = tempfile::tempdir().expect("dir");
    let path = source.path().join("chain.rcexport");
    let engine = engine_in(source.path()).await;
    let target = create(&engine, "target").await;
    chain(&engine, target).await;
    write(&engine, &path).await;
    let there = tempfile::tempdir().expect("dir");
    let other = engine_in(there.path()).await;
    let all = report(&other, import(&path, None, true, None)).await;
    let done = report(&other, import(&path, None, false, keys(&all, &["inner"]))).await;
    let target = row(&done, "target");
    assert_eq!(target.status, RowStatus::Created);
    assert_eq!(target.warning.as_deref(), Some("jump_missing"));
    assert_eq!(named(&here(&other).await, "target").jump_id, None);
}
