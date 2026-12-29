//! The sealed half goes with the master password it was made under, and its keychain entry is
//! remembered until it is deleted.

use super::SystemSeal;
use crate::{Db, DbError, RekeyError, VaultMeta, VaultRemoval};

fn meta(salt: u8) -> VaultMeta {
    VaultMeta {
        version: 1,
        kdf: "argon2id".into(),
        m_cost_kib: 64,
        t_cost: 1,
        p_cost: 1,
        salt: vec![salt; 16],
        verifier: vec![1; 41],
    }
}

fn seal(entry: char, salt: u8) -> SystemSeal {
    SystemSeal {
        entry: entry.to_string().repeat(32),
        salt: vec![salt; 16],
        sealed: vec![entry as u8; 73],
    }
}

async fn with_vault() -> Db {
    let db = Db::open_in_memory().await.expect("db");
    assert!(db.insert_vault_meta(&meta(1)).await.expect("vault"));
    db
}

#[tokio::test]
async fn an_entry_is_a_leftover_until_its_half_is_stored_and_after_it_goes() {
    let db = with_vault().await;
    assert_eq!(db.system_seal().await.expect("read"), None, "off at first");
    let first = seal('a', 1);
    db.note_system_entry(&first.entry).await.expect("noted");
    // Another window that starts now leaves an entry alone that is still being written.
    assert!(db.system_leftovers().await.expect("read").is_empty());
    db.system_entry_due(&first.entry).await.expect("due");
    assert_eq!(db.system_leftovers().await.expect("read"), [&*first.entry]);
    db.store_system_seal(&first).await.expect("stored");
    assert_eq!(db.system_seal().await.expect("read"), Some(first.clone()));
    assert!(db.system_leftovers().await.expect("read").is_empty());
    let second = seal('b', 1);
    db.store_system_seal(&second).await.expect("replaced");
    assert_eq!(db.system_leftovers().await.expect("read"), [&*first.entry]);
    db.system_entry_gone(&first.entry).await.expect("gone");
    db.forget_system_seal().await.expect("off");
    assert_eq!(db.system_seal().await.expect("read"), None);
    assert_eq!(db.system_leftovers().await.expect("read"), [&*second.entry]);
    assert_eq!(format!("{second:?}"), "SystemSeal([redacted])");
}

#[tokio::test]
async fn a_new_master_password_and_the_vaults_removal_take_the_half() {
    let db = with_vault().await;
    db.store_system_seal(&seal('a', 1)).await.expect("stored");
    db.rekey_secrets(&[], &meta(2), |_, _, value| {
        Ok::<_, std::convert::Infallible>(value.to_vec())
    })
    .await
    .map_err(|error| match error {
        RekeyError::Db(error) => error,
        RekeyError::Rewrite(never) => match never {},
    })
    .expect("changed");
    assert_eq!(db.system_seal().await.expect("read"), None);
    let stale = db.store_system_seal(&seal('b', 1)).await;
    assert!(matches!(stale, Err(DbError::VaultChanged)), "{stale:?}");
    db.store_system_seal(&seal('c', 2)).await.expect("stored");
    let removed = db.remove_vault_meta(&[]).await.expect("removed");
    assert_eq!(removed, VaultRemoval::Removed);
    assert_eq!(db.system_seal().await.expect("read"), None);
    assert_eq!(db.system_leftovers().await.expect("read").len(), 2);
}

#[tokio::test]
async fn locks_are_counted() {
    let db = with_vault().await;
    assert_eq!(db.vault_locks().await.expect("read"), 0);
    db.count_vault_lock().await.expect("counted");
    db.count_vault_lock().await.expect("counted");
    assert_eq!(db.vault_locks().await.expect("read"), 2);
}

#[tokio::test]
async fn only_the_half_that_did_not_fit_goes() {
    let db = with_vault().await;
    db.store_system_seal(&seal('b', 1)).await.expect("stored");
    let of = |entry: char| entry.to_string().repeat(32);
    assert!(!db.forget_system_seal_of(&of('a')).await.expect("another's"));
    assert!(db.system_seal().await.expect("read").is_some());
    assert!(db.forget_system_seal_of(&of('b')).await.expect("its own"));
    assert_eq!(db.system_seal().await.expect("read"), None);
}

/// A restore keeps no half of the backup, neither waiting nor swapped in, and hands on the entries of
/// the database it replaced.
#[tokio::test]
async fn a_restore_hands_on_the_entries_and_keeps_no_half() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join(crate::DB_FILE);
    let db = Db::open(&path).await.expect("db");
    assert!(db.insert_vault_meta(&meta(1)).await.expect("vault"));
    db.store_system_seal(&seal('a', 1)).await.expect("stored");
    // A copy no rCommander made: one of ours holds no half to begin with.
    let backup = dir.path().join("backup.db");
    copied_whole(&db, &backup).await;
    assert!(holds(&backup, &seal('a', 1).sealed));
    let report = db.restore_from(&backup).await.expect("staged");
    assert!(!holds(&report.staged, &seal('a', 1).sealed), "waiting");
    // Switched on anew before the restart, with an entry the keychain kept before.
    db.store_system_seal(&seal('b', 1)).await.expect("stored");
    db.close().await;
    assert!(crate::apply_pending_restore(&path).await.expect("swapped"));
    assert!(!holds(&path, &seal('a', 1).sealed), "swapped in");
    let restored = Db::open(&path).await.expect("db");
    assert_eq!(restored.system_seal().await.expect("read"), None);
    restored.adopt_system_leftovers().await.expect("adopted");
    let left = restored.system_leftovers().await.expect("read");
    assert_eq!(left, ["a".repeat(32), "b".repeat(32)]);
    restored
        .adopt_system_leftovers()
        .await
        .expect("nothing left");
    restored.close().await;
}

/// A backup keeps neither the half nor the entries' names; the original goes on with both.
#[tokio::test]
async fn a_backup_holds_no_half_and_no_entry() {
    let dir = tempfile::tempdir().expect("temp dir");
    let db = Db::open(dir.path().join(crate::DB_FILE)).await.expect("db");
    assert!(db.insert_vault_meta(&meta(1)).await.expect("vault"));
    for entry in ['a', 'b'] {
        db.store_system_seal(&seal(entry, 1)).await.expect("stored");
    }
    let backup = dir.path().join("backup.db");
    db.backup_to(&backup, false).await.expect("backup");
    for entry in ['a', 'b'] {
        let SystemSeal { entry, sealed, .. } = seal(entry, 1);
        assert!(!holds(&backup, &sealed));
        assert!(!holds(&backup, entry.as_bytes()));
    }
    assert!(
        super::known_entries(&backup)
            .await
            .expect("read")
            .is_empty()
    );
    assert_eq!(db.system_seal().await.expect("read"), Some(seal('b', 1)));
    assert_eq!(
        db.system_leftovers().await.expect("read"),
        [seal('a', 1).entry]
    );
}

/// The entry of another profile, whose copy is restored here, is not this one's to delete.
#[tokio::test]
async fn a_restore_leaves_the_entries_of_another_profile_alone() {
    let dir = tempfile::tempdir().expect("temp dir");
    let theirs = Db::open(dir.path().join("theirs.db")).await.expect("db");
    assert!(theirs.insert_vault_meta(&meta(1)).await.expect("vault"));
    theirs
        .store_system_seal(&seal('a', 1))
        .await
        .expect("stored");
    let copy = dir.path().join("copy.db");
    copied_whole(&theirs, &copy).await;
    let path = dir.path().join(crate::DB_FILE);
    let ours = Db::open(&path).await.expect("db");
    assert!(ours.insert_vault_meta(&meta(2)).await.expect("vault"));
    ours.store_system_seal(&seal('b', 2)).await.expect("stored");
    ours.restore_from(&copy).await.expect("staged");
    ours.close().await;
    assert!(crate::apply_pending_restore(&path).await.expect("swapped"));
    let restored = Db::open(&path).await.expect("db");
    restored.adopt_system_leftovers().await.expect("adopted");
    assert_eq!(restored.system_seal().await.expect("read"), None);
    let left = restored.system_leftovers().await.expect("read");
    assert_eq!(left, [seal('b', 2).entry]);
}

/// Every table as it is, the sealed half with it.
async fn copied_whole(db: &Db, target: &std::path::Path) {
    sqlx::query("VACUUM INTO ?")
        .bind(target.to_str().expect("a plain path"))
        .execute(db.readers())
        .await
        .expect("copied");
}

/// A database from before the migration has neither table: the entries wait in its settings.
#[tokio::test]
async fn an_older_database_takes_the_entries_in_after_its_migration() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("old.db");
    let options = sqlx::sqlite::SqliteConnectOptions::new()
        .filename(&path)
        .create_if_missing(true);
    let mut old = <sqlx::SqliteConnection as sqlx::Connection>::connect_with(&options)
        .await
        .expect("a file");
    sqlx::query(
        "CREATE TABLE settings (key TEXT PRIMARY KEY NOT NULL, \
         value TEXT NOT NULL CHECK (json_valid(value))) STRICT",
    )
    .execute(&mut old)
    .await
    .expect("its settings");
    sqlx::Connection::close(old).await.expect("closed");
    assert!(super::known_entries(&path).await.expect("read").is_empty());
    let entries = ["c".repeat(32)];
    super::forget_restored(&path, &entries).await.expect("kept");
    let mut old = <sqlx::SqliteConnection as sqlx::Connection>::connect_with(&options)
        .await
        .expect("a file");
    let value: String = sqlx::query_scalar("SELECT value FROM settings WHERE key = ?")
        .bind(super::CARRIED_KEY)
        .fetch_one(&mut old)
        .await
        .expect("the entries");
    assert_eq!(value, serde_json::Value::from(entries.to_vec()).to_string());
}

fn holds(file: &std::path::Path, bytes: &[u8]) -> bool {
    let content = std::fs::read(file).expect("read");
    content.windows(bytes.len()).any(|part| part == bytes)
}
