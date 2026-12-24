//! Which version runs after a start.

use rc_db::{Db, StoredPlugin};
use rc_plugin_host::{
    installed, key_fingerprint, sha256_hex,
    test_support::{signing_key, viewer_package},
};

use super::*;
use crate::{Command, test_support};

const ID: &str = "019d0000-0000-7000-8000-0000000000a1";

#[test]
fn a_pending_version_is_fixed_only_where_a_newer_one_would_run() {
    let row = |active: Option<&str>, staged: Option<&str>, pending: Option<&str>| StoredPlugin {
        id: ID.to_owned(),
        enabled: true,
        active_version: active.map(str::to_owned),
        staged_version: staged.map(str::to_owned),
        pending_version: pending.map(str::to_owned),
        bundled: false,
        installed_at: String::new(),
        updated_at: String::new(),
    };
    let (one, two, three) = ("1.0.0", "1.1.0", "2.0.0");
    let fixed = |row: StoredPlugin, loaded: &[&str]| active_after(&row, loaded);
    let update = || row(Some(one), None, Some(two));
    assert_eq!(fixed(update(), &[one, two]), None, "the newest");
    assert_eq!(fixed(update(), &[one, two, three]).as_deref(), Some(two));
    let staged = row(Some(one), Some(three), Some(two));
    assert_eq!(fixed(staged, &[one, two, three]), None, "a staged one");
    // One that does not verify leaves the choice there was.
    assert_eq!(fixed(update(), &[one, three]).as_deref(), Some(one));
}

/// After going back from 2.0.0 the update to 1.1.0 is what runs from the next start on.
#[tokio::test]
async fn an_update_after_going_back_runs_and_not_the_version_gone_back_from() {
    let root = tempfile::tempdir().expect("temp dir");
    let engine = test_support::headless(root.path()).await;
    let db = Db::open_in_memory().await.expect("db");
    assert!(engine.attach_db(db.clone()));
    assert!(engine.attach_plugins(root.path().join("data"), None));
    let install = async |version: &str| {
        let key = signing_key(7);
        let bytes = viewer_package(ID, version, "author-v1", &key, true);
        let path = root.path().join(format!("{version}.rcplug"));
        std::fs::write(&path, &bytes).expect("write");
        let install = Command::InstallPlugin {
            path: path.display().to_string(),
            fingerprint: Some(key_fingerprint(&key.verifying_key())),
            digest: sha256_hex(&bytes),
        };
        engine.dispatch(install).await.expect("installed");
    };
    let runs = || {
        let mut listed = installed::list(&root.path().join("data")).expect("listed");
        listed.remove(0).manifest.version
    };
    install("1.0.0").await;
    install("2.0.0").await;
    engine.start_plugins().await.expect("a start");
    assert_eq!(runs(), "2.0.0");
    let rollback = Command::RollbackPlugin { id: ID.to_owned() };
    engine.dispatch(rollback).await.expect("rolled back");
    assert_eq!(runs(), "1.0.0");

    install("1.1.0").await;
    engine.start_plugins().await.expect("a start");
    assert_eq!(runs(), "1.1.0");
    engine.start_plugins().await.expect("another start");
    assert_eq!(runs(), "1.1.0");

    // A later one still takes over.
    install("2.1.0").await;
    engine.start_plugins().await.expect("a start");
    assert_eq!(runs(), "2.1.0");
    let row = db.plugin(ID).await.expect("read").expect("a row");
    assert_eq!((row.active_version, row.pending_version), (None, None));
}
