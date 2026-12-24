//! A connection saved by a second window on the same database: this one goes on with nothing it was
//! told before, and sends nothing until it knows better.

use std::path::Path;

use super::*;

pub(super) async fn second_window(root: &Path) -> Engine {
    let engine = test_support::engine_in(root).await;
    assert!(engine.attach_plugins(root.join("data"), None));
    let password = SecretParam::from("correct horse battery");
    engine
        .dispatch(Command::UnlockVault { password })
        .await
        .expect("the same vault");
    engine
}

fn count(seen: &Mutex<Vec<String>>) -> usize {
    seen.lock().unwrap_or_else(PoisonError::into_inner).len()
}

/// The tree here is made for the old address when the new address and its values are stored: they
/// are not sent to the old one.
#[tokio::test]
async fn a_new_value_never_goes_to_the_old_address() {
    let ((old, seen_old), (new, seen_new)) = (server().await, server().await);
    let (root, engine) = setup().await;
    let saved = save(&engine, backups(&format!("http://127.0.0.1:{old}/"))).await;
    let id = saved.expect("saved");
    let place = format!("teststore://{id}/");
    assert!(engine.locate_tree(&place).await.is_some());

    let other = second_window(root.path()).await;
    let moved = PluginConnectionRequest {
        id: Some(id),
        ..backups(&format!("http://127.0.0.1:{new}/"))
    };
    save(&other, moved).await.expect("moved");

    let refused = open(&engine, id).await;
    assert_eq!(refused.code(), "plugin_connection_changed");
    assert_eq!((count(&seen_old), count(&seen_new)), (0, 0));
    // Opened again it is the connection as stored now.
    let refused = open(&engine, id).await;
    assert_ne!(refused.code(), "plugin_connection_changed");
    assert_eq!(count(&seen_old), 0);
    assert!(count(&seen_new) > 0, "{refused:?}");
}

/// A tree that is in use opens no further store once its approval was taken back elsewhere.
#[tokio::test]
async fn a_further_store_asks_what_is_stored_now() {
    let (port, seen) = server().await;
    let address = format!("http://127.0.0.1:{port}/");
    let (root, engine) = setup().await;
    let id = save(&engine, backups(&address)).await.expect("saved");
    open(&engine, id).await;
    let before = count(&seen);
    assert!(before > 0);

    let other = second_window(root.path()).await;
    let mut taken_back = unchanged(id, &address);
    taken_back.approve = false;
    save(&other, taken_back).await.expect("saved");
    engine.retire_stores_for_test();
    let refused = open(&engine, id).await;
    assert_eq!(refused.code(), "plugin_connection_changed");
    assert_eq!(open(&engine, id).await.code(), "plugin_not_approved");
    assert_eq!(count(&seen), before);
}

/// What is saved is for the plugin the person saw: one signed by another key by now gets nothing.
#[tokio::test]
async fn a_plugin_signed_by_another_key_than_shown_is_refused() {
    let (_root, engine) = setup().await;
    let seen = PluginConnectionRequest {
        plugin_key: "another".to_owned(),
        ..backups(ADDRESS)
    };
    let refused = save(&engine, seen).await.expect_err("another key");
    assert_eq!(refused.code(), "plugin_connection_other_key");
    assert!(list(&engine).await.is_empty());

    let id = save(&engine, backups(ADDRESS)).await.expect("saved");
    let moved = PluginConnectionRequest {
        name: "Archive".to_owned(),
        plugin_key: "another".to_owned(),
        ..unchanged(id, ADDRESS)
    };
    let refused = save(&engine, moved).await.expect_err("another key");
    assert_eq!(refused.code(), "plugin_connection_other_key");
    let kept = list(&engine).await.remove(0);
    assert_eq!(kept.name, "Backups");
    let form = kept.form.expect("the form");
    assert_eq!(form.plugin_key, backups(ADDRESS).plugin_key);
}
