use super::*;
use crate::connections::ConnectionDraft;

const SOURCE: &str = "plugin:019d0000-0000-7000-8000-0000000000b1";

async fn with_connection() -> (Db, ConnectionId) {
    let db = Db::open_in_memory().await.expect("open");
    let draft = ConnectionDraft::new("web", "example.org");
    let id = db.create_connection(None, &draft).await.expect("create").id;
    (db, id)
}

fn reference(id: ConnectionId, kind: SecretKind, entry: &str) -> SecretSourceRef {
    SecretSourceRef {
        connection_id: id,
        kind,
        source: SOURCE.to_owned(),
        entry_id: entry.to_owned(),
        entry_label: format!("{entry} (root)"),
    }
}

#[tokio::test]
async fn a_reference_is_set_replaced_read_and_removed() {
    let (db, id) = with_connection().await;
    assert_eq!(db.secret_sources(id).await.expect("read"), Vec::new());
    db.set_secret_source(&reference(id, SecretKind::Password, "a"))
        .await
        .expect("set");
    db.set_secret_source(&reference(id, SecretKind::Password, "b"))
        .await
        .expect("replace");
    db.set_secret_source(&reference(id, SecretKind::Key, "k"))
        .await
        .expect("set");
    assert_eq!(
        db.secret_source(id, SecretKind::Password)
            .await
            .expect("read"),
        Some(reference(id, SecretKind::Password, "b"))
    );
    assert_eq!(db.secret_sources(id).await.expect("read").len(), 2);
    // The vault's columns are untouched: a reference is no stored secret.
    assert_eq!(
        db.connection(id).await.expect("read").secrets,
        crate::SecretFlags::default()
    );

    assert!(
        db.remove_secret_source(id, SecretKind::Password)
            .await
            .expect("remove")
    );
    assert!(
        !db.remove_secret_source(id, SecretKind::Password)
            .await
            .expect("again")
    );
    assert_eq!(
        db.secret_source(id, SecretKind::Password)
            .await
            .expect("read"),
        None
    );
}

#[tokio::test]
async fn a_missing_connection_or_a_bad_source_is_refused() {
    let (db, id) = with_connection().await;
    let gone = ConnectionId(id.0 + 1);
    assert!(matches!(
        db.set_secret_source(&reference(gone, SecretKind::Password, "a"))
            .await,
        Err(ConnectionError::ConnectionNotFound { .. })
    ));
    for source in ["plugin:short", "keepass", ""] {
        let bad = SecretSourceRef {
            source: source.to_owned(),
            ..reference(id, SecretKind::Password, "a")
        };
        assert!(db.set_secret_source(&bad).await.is_err(), "{source}");
    }
    let wincred = SecretSourceRef {
        source: "wincred".to_owned(),
        ..reference(id, SecretKind::Password, "a")
    };
    db.set_secret_source(&wincred).await.expect("wincred");
}

#[tokio::test]
async fn deleting_a_connection_deletes_its_references() {
    let (db, id) = with_connection().await;
    db.set_secret_source(&reference(id, SecretKind::Password, "a"))
        .await
        .expect("set");
    db.delete_connection(id).await.expect("delete");
    assert_eq!(db.secret_sources(id).await.expect("read"), Vec::new());
}

/// A one-time code from a password manager (RC-060-08, migration 0034): a plugin holds the
/// reference, the credential manager - a fixed value, no code - does not.
#[tokio::test]
async fn a_code_reference_is_a_plugin_s_alone() {
    let (db, id) = with_connection().await;
    db.set_secret_source(&reference(id, SecretKind::TotpSeed, "t"))
        .await
        .expect("a plugin's code");
    assert_eq!(
        db.secret_source(id, SecretKind::TotpSeed)
            .await
            .expect("read"),
        Some(reference(id, SecretKind::TotpSeed, "t"))
    );
    let wincred = SecretSourceRef {
        source: "wincred".to_owned(),
        ..reference(id, SecretKind::TotpSeed, "t")
    };
    assert!(db.set_secret_source(&wincred).await.is_err());
    assert_eq!(
        db.secret_source(id, SecretKind::TotpSeed)
            .await
            .expect("read")
            .map(|kept| kept.source),
        Some(SOURCE.to_owned())
    );
}

/// RC-120-95: a database filled at schema 33 keeps every row through the later migrations; 34
/// rebuilds the table of the references to a password manager.
#[tokio::test]
async fn a_filled_database_keeps_its_rows_through_the_later_migrations() {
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
        .run_to(33, &mut old)
        .await
        .expect("schema 33");
    let plugin = format!("plugin:{}", "k".repeat(36));
    for sql in [
        "INSERT INTO settings (key, value) VALUES ('theme', '\"dark\"')".to_owned(),
        "INSERT INTO connection_folders (id, name) VALUES (7, 'prod')".to_owned(),
        "INSERT INTO credentials (id, folder_id, name, username, password_enc) \
         VALUES (3, 7, 'login', 'me', x'010203')"
            .to_owned(),
        "INSERT INTO connections (id, folder_id, name, kind, host, port, auth_method, credential_id) \
         VALUES (5, 7, 'web', 'ssh', 'example.org', 22, 'password', 3)"
            .to_owned(),
        "INSERT INTO secret_sources (connection_id, kind, source, entry_id, entry_label) \
         VALUES (5, 'password', 'wincred', 'rc:web', 'web')"
            .to_owned(),
        format!(
            "INSERT INTO secret_sources (connection_id, kind, source, entry_id, entry_label) \
             VALUES (5, 'passphrase', '{plugin}', 'id-1', 'key of web')"
        ),
    ] {
        sqlx::query(sqlx::AssertSqlSafe(sql.clone()))
            .execute(&mut old)
            .await
            .unwrap_or_else(|error| panic!("{sql}: {error}"));
    }
    let mut before = Vec::new();
    for table in FILLED {
        before.push(rows(&mut old, table).await);
    }
    old.close().await.expect("close");

    crate::Db::open(&path)
        .await
        .expect("migrates")
        .close()
        .await;
    let mut new = SqliteConnection::connect_with(&options)
        .await
        .expect("connect");
    for (table, before) in FILLED.iter().zip(before) {
        assert!(!before.is_empty(), "{table} was filled");
        assert_eq!(rows(&mut new, table).await, before, "{table}");
    }
}

/// The filled tables, each with the columns it had at schema 33 that must not change.
const FILLED: [&str; 5] = [
    "SELECT key || '|' || value FROM settings ORDER BY key",
    "SELECT id || '|' || name FROM connection_folders ORDER BY id",
    "SELECT id || '|' || folder_id || '|' || name || '|' || username || '|' || hex(password_enc) \
     FROM credentials ORDER BY id",
    "SELECT id || '|' || folder_id || '|' || name || '|' || host || '|' || credential_id \
     FROM connections ORDER BY id",
    "SELECT connection_id || '|' || kind || '|' || source || '|' || entry_id || '|' || \
     entry_label || '|' || updated_at FROM secret_sources ORDER BY kind",
];

async fn rows(connection: &mut sqlx::SqliteConnection, sql: &'static str) -> Vec<String> {
    sqlx::query_scalar(sql)
        .fetch_all(connection)
        .await
        .expect("rows")
}
