//! "Revoke key..." and "Withdraw version..." through `apply` (RC-120-25), against an engine over a
//! database and a plugin folder: each asks first, Cancel and Escape change nothing, the answer
//! revokes, the plugin stops where the viewer adapter reads it (`installed::list`) and stays
//! listed with the reason, and the button waits afterwards.

use rc_db::Db;
use rc_plugin_host::{
    installed,
    test_support::{signing_key, viewer_package},
};

use super::{Revoke, RevokeMsg, offered};
use crate::{
    app::{
        Message,
        harness::{Harness, headless_engine},
        settings::{
            self, Page, SettingsMessage,
            plugins::{PluginsMsg, PluginsPage, page_message},
        },
    },
    i18n::t,
};

const ID: &str = "019d0000-0000-7000-8000-0000000000a1";

/// The settings open on the Plugins page with `ID` installed from its preview - its key
/// confirmed there - and selected.
async fn installed(root: &tempfile::TempDir) -> Harness {
    let engine = headless_engine(root.path()).await;
    let db = Db::open_in_memory().await.expect("db");
    assert!(engine.attach_db(db.clone()));
    assert!(engine.attach_plugins(root.path().join("data"), None));
    let mut harness = Harness::new(engine);
    harness.app.db = Some(db.clone());
    harness.send(Message::Settings(SettingsMessage::Open)).await;
    let loaded = settings::load(harness.app.engine().clone(), db).await;
    harness
        .send(Message::Settings(SettingsMessage::Loaded(
            loaded.map(Box::new),
        )))
        .await;
    harness
        .send(Message::Settings(SettingsMessage::Page(Page::Plugins)))
        .await;
    let path = root.path().join("csv.rcplug");
    let bytes = viewer_package(ID, "1.0.0", "author-v1", &signing_key(7), true);
    std::fs::write(&path, bytes).expect("write");
    harness
        .send(page_message(PluginsMsg::Path(path.display().to_string())))
        .await;
    harness.send(page_message(PluginsMsg::Preview)).await;
    harness.send(page_message(PluginsMsg::Install)).await;
    harness
        .send(page_message(PluginsMsg::Select(ID.to_owned())))
        .await;
    assert_eq!(loaded_versions(root), ["1.0.0"]);
    harness
}

fn page(harness: &Harness) -> &PluginsPage {
    &harness.app.settings.as_ref().expect("open").plugins
}

fn revoke(message: RevokeMsg) -> Message {
    page_message(PluginsMsg::Revoke(message))
}

/// What the viewer adapter would load.
fn loaded_versions(root: &tempfile::TempDir) -> Vec<String> {
    installed::list(&root.path().join("data"))
        .expect("list")
        .into_iter()
        .map(|plugin| plugin.manifest.version)
        .collect()
}

/// Whether the selected plugin offers the question `message` opens.
fn offers(harness: &Harness, message: RevokeMsg) -> bool {
    let page = page(harness);
    let plugin = page.plugin(ID).expect("listed");
    offered(page, plugin, message).is_some()
}

#[tokio::test]
async fn revoke_key_asks_first_and_the_plugin_stops_and_stays_listed_as_revoked() {
    let root = tempfile::tempdir().expect("temp dir");
    let mut harness = installed(&root).await;
    assert!(offers(&harness, RevokeMsg::AskKey));

    // Cancel and Escape close the question; nothing is revoked.
    harness.send(revoke(RevokeMsg::AskKey)).await;
    let Some(Revoke::Key { fingerprint, .. }) = page(&harness).revoke.clone() else {
        panic!("the key's question");
    };
    crate::app::field_walk::settle_probe::waits(
        crate::app::field_walk::ring_settings_tests::settings_window(&harness),
        "Revoke",
    )
    .await;
    assert_eq!(
        fingerprint,
        rc_plugin_host::key_fingerprint(&signing_key(7).verifying_key())
    );
    harness.send(revoke(RevokeMsg::Cancel)).await;
    assert!(page(&harness).revoke.is_none());
    harness.send(revoke(RevokeMsg::AskKey)).await;
    harness.press("Escape").await;
    assert!(page(&harness).revoke.is_none());
    assert!(
        harness.app.settings.is_some(),
        "Escape took the question only"
    );
    assert_eq!(loaded_versions(&root), ["1.0.0"]);

    // Enter answers: the key is revoked and the plugin no longer loads.
    harness.send(revoke(RevokeMsg::AskKey)).await;
    harness.press("Enter").await;
    assert!(loaded_versions(&root).is_empty());
    let dialog = harness.app.settings.as_ref().expect("open");
    assert!(!dialog.plugins.busy && dialog.plugins.revoke.is_none());
    assert_eq!(
        dialog.note.clone(),
        Some((t!("settings.plugins.key_revoked_note").to_owned(), false))
    );
    let plugin = page(&harness).plugin(ID).expect("still listed");
    assert_eq!(plugin.refused.as_deref(), Some("plugin_key_revoked"));
    assert!(
        !offers(&harness, RevokeMsg::AskKey),
        "nothing left to revoke"
    );
    assert!(!offers(&harness, RevokeMsg::AskVersion), "nothing runs");
}

#[tokio::test]
async fn withdraw_version_asks_first_and_the_version_stops() {
    let root = tempfile::tempdir().expect("temp dir");
    let mut harness = installed(&root).await;
    assert!(offers(&harness, RevokeMsg::AskVersion));
    harness.send(revoke(RevokeMsg::AskVersion)).await;
    assert_eq!(
        page(&harness).revoke,
        Some(Revoke::Version {
            id: ID.to_owned(),
            plugin: page(&harness).plugin(ID).expect("listed").name.clone(),
            version: "1.0.0".to_owned(),
        })
    );
    // A second question waits while one is open.
    assert!(!offers(&harness, RevokeMsg::AskKey));

    harness.send(revoke(RevokeMsg::Confirm)).await;
    assert!(loaded_versions(&root).is_empty());
    let dialog = harness.app.settings.as_ref().expect("open");
    assert_eq!(
        dialog.note.clone(),
        Some((t!("settings.plugins.withdrawn_note").to_owned(), false))
    );
    let plugin = page(&harness).plugin(ID).expect("still listed");
    assert_eq!(plugin.refused.as_deref(), Some("plugin_digest_revoked"));
    assert_eq!(
        plugin.versions[0].refused.as_deref(),
        Some("plugin_digest_revoked")
    );
    assert!(!offers(&harness, RevokeMsg::AskVersion), "nothing runs");
}
