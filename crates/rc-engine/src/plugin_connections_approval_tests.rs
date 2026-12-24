//! What an approval was given for (RC-130-30): the address, the key and the slots kept for the
//! host's signature. Another version of the plugin, an old list or an old form does not widen it.

use std::path::Path;

use rc_plugin_host::test_support::repackaged;

use super::{elsewhere::second_window, *};

/// Installs the test plugin once more as `version`; one that does not sign fills its slots into
/// its requests itself.
async fn install(root: &Path, engine: &Engine, version: &str, signs: bool) {
    let first = std::fs::read(root.join("store.rcplug")).expect("the package");
    let named = format!("\nversion = \"{version}\"\n");
    let bytes = repackaged(&first, &signing_key(9), |manifest| {
        let lines = manifest.replace("\nversion = \"1.0.0\"\n", &named);
        let kept = lines
            .lines()
            .filter(|line| signs || !line.starts_with("sign = "));
        kept.map(|line| format!("{line}\n")).collect()
    });
    let path = root.join(format!("store-{version}.rcplug"));
    std::fs::write(&path, &bytes).expect("write");
    let install = Command::InstallPlugin {
        path: path.display().to_string(),
        fingerprint: None,
        digest: sha256_hex(&bytes),
    };
    engine.dispatch(install).await.expect("installed");
}

/// Renames a folder; on Windows a virus scanner still looking into it holds it a moment longer.
async fn moved(from: &Path, to: &Path) {
    let mut tries = 0;
    while let Err(error) = std::fs::rename(from, to) {
        tries += 1;
        let held = cfg!(windows) && error.kind() == std::io::ErrorKind::PermissionDenied;
        assert!(held && tries < 100, "{} stays: {error}", from.display());
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
}

/// The connection's reason, and whether its form shows the approval.
async fn standing(engine: &Engine) -> (Option<String>, bool) {
    let info = list(engine).await.remove(0);
    (info.reason, info.form.expect("the form").approved)
}

fn count(seen: &Mutex<Vec<String>>) -> usize {
    seen.lock().unwrap_or_else(PoisonError::into_inner).len()
}

/// The approval stays with an update that signs as before. One that would fill in the values itself
/// needs the person's word again; the values stay, and nothing is sent before.
#[tokio::test]
async fn an_update_that_no_longer_signs_is_approved_anew() {
    let (port, seen) = server().await;
    let address = format!("http://127.0.0.1:{port}/");
    let (root, engine) = setup().await;
    let id = save(&engine, backups(&address)).await.expect("saved");
    install(root.path(), &engine, "1.1.0", true).await;
    engine.start_plugins().await.expect("a start");
    assert_eq!(standing(&engine).await, (None, true));

    install(root.path(), &engine, "1.2.0", false).await;
    assert_eq!(standing(&engine).await, (None, true), "1.1.0 runs still");
    engine.start_plugins().await.expect("a start");
    let asked = (Some("plugin_not_approved".to_owned()), false);
    assert_eq!(standing(&engine).await, asked);
    assert_eq!(open(&engine, id).await.code(), "plugin_not_approved");
    assert_eq!(count(&seen), 0);
    let form = list(&engine).await.remove(0).form.expect("the form");
    assert_eq!(form.stored, ["access_key", "secret_key"]);

    let approved = unchanged(id, &address);
    save(&engine, approved).await.expect("approved");
    assert_eq!(standing(&engine).await, (None, true));
}

/// The same for a version gone back to, which no preview shows.
#[tokio::test]
async fn a_version_gone_back_to_that_does_not_sign_is_approved_anew() {
    let (root, engine) = setup().await;
    let id = save(&engine, backups(ADDRESS)).await.expect("saved");
    install(root.path(), &engine, "0.9.0", false).await;
    let rollback = Command::RollbackPlugin { id: ID.to_owned() };
    engine.dispatch(rollback).await.expect("rolled back");
    let asked = (Some("plugin_not_approved".to_owned()), false);
    assert_eq!(standing(&engine).await, asked);
    assert_eq!(open(&engine, id).await.code(), "plugin_not_approved");
}

/// Leaves the approval of connection `id` as an earlier rCommander stored it: without its slots.
async fn as_before(db: &rc_db::Db, id: rc_db::PluginConnectionId) {
    let stored = db.plugin_connection(id).await.expect("stored");
    let old = rc_db::PluginConnectionDraft {
        folder_id: None,
        name: stored.name,
        plugin_id: stored.plugin_id,
        plugin_key: stored.plugin_key,
        address: stored.address,
        fields: stored.fields,
        approved: true,
        signed_slots: None,
    };
    db.update_plugin_connection(id, &old).await.expect("stored");
}

/// An approval from before the slots were stored is not lost: the start completes it with what the
/// version that ran until then signs with, before an update takes over.
#[tokio::test]
async fn an_older_approval_is_completed_by_the_version_that_ran() {
    for signs in [true, false] {
        let (root, engine) = setup().await;
        let id = save(&engine, backups(ADDRESS)).await.expect("saved");
        let db = engine.db().expect("db").clone();
        as_before(&db, id).await;
        install(root.path(), &engine, "1.1.0", signs).await;
        engine.start_plugins().await.expect("a start");
        let expected = match signs {
            true => (None, true),
            false => (Some("plugin_not_approved".to_owned()), false),
        };
        assert_eq!(standing(&engine).await, expected);
        let now = db.plugin_connection(id).await.expect("stored");
        assert_eq!(
            now.signed_slots.as_deref(),
            Some(&["access_key", "secret_key", "session_token"].map(str::to_owned)[..])
        );
    }
}

/// Such an approval whose plugin did not verify at that start is taken back: the version installed
/// afterwards does not settle what the earlier one was approved for.
#[tokio::test]
async fn an_older_approval_nobody_can_complete_is_taken_back() {
    let (root, engine) = setup().await;
    let id = save(&engine, backups(ADDRESS)).await.expect("saved");
    as_before(engine.db().expect("db"), id).await;
    let (data, away) = (root.path().join("data"), root.path().join("away"));
    moved(&data, &away).await;
    engine.start_plugins().await.expect("a start without them");
    let left = engine.db().expect("db").plugin_connection(id).await;
    assert!(!left.expect("stored").approved, "taken back at that start");
    if data.exists() {
        std::fs::remove_dir_all(&data).expect("remove");
    }
    moved(&away, &data).await;
    install(root.path(), &engine, "1.1.0", false).await;
    engine.start_plugins().await.expect("a start");
    engine.start_plugins().await.expect("another");
    let asked = (Some("plugin_not_approved".to_owned()), false);
    assert_eq!(standing(&engine).await, asked);
    let form = list(&engine).await.remove(0).form.expect("the form");
    assert_eq!(form.stored, ["access_key", "secret_key"]);
}

/// Another name or folder, chosen from a list read before another window took the approval back and
/// entered another address, brings neither back. A form filled before that is refused.
#[tokio::test]
async fn an_old_list_or_form_brings_no_approval_back() {
    let (root, engine) = setup().await;
    let id = save(&engine, backups(ADDRESS)).await.expect("saved");
    let shown = list(&engine).await.remove(0).form;
    let other = second_window(root.path()).await;
    let mut moved = unchanged(id, "https://other.example.net/");
    moved.approve = false;
    save(&other, moved).await.expect("moved");

    let place = PluginConnectionPlace {
        connection: id,
        name: "Archive".to_owned(),
        folder: None,
    };
    let placed = engine.dispatch(Command::PlacePluginConnection(place)).await;
    placed.expect("renamed");
    let now = list(&engine).await.remove(0);
    assert_eq!(now.name, "Archive");
    let form = now.form.expect("the form");
    assert_eq!(form.address, "https://other.example.net/");
    assert!(!form.approved);

    let stale = PluginConnectionRequest {
        seen: shown,
        ..unchanged(id, ADDRESS)
    };
    let refused = save(&engine, stale).await.expect_err("changed since");
    assert_eq!(refused.code(), "plugin_connection_changed");
    let after = list(&engine).await.remove(0).form;
    assert_eq!(after.as_ref(), Some(&form));
    let fresh = PluginConnectionRequest {
        seen: after,
        ..unchanged(id, ADDRESS)
    };
    save(&engine, fresh).await.expect("what is stored was seen");
}
