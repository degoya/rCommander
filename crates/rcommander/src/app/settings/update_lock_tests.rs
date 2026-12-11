//! The automatic install's choice through `apply`, against an engine whose self-update did not
//! start - the installation `unknown`, as a test runs it.

use rc_engine::{UpdateStatus, settings::UPDATE_AUTO_KEY};

use super::super::{SettingsMessage, draft::Field, save};
use crate::{
    app::{Message, harness::Harness, update_ui::UpdateMsg},
    i18n::{error_text, t},
};

/// The settings open over a database of their own, loaded, and the engine's status read.
async fn opened() -> (tempfile::TempDir, Harness, UpdateStatus) {
    let root = tempfile::tempdir().expect("temp dir");
    let db = rc_db::Db::open_in_memory().await.expect("db");
    let mut harness = Harness::on_db(root.path(), db.clone()).await;
    harness.app.db = Some(db.clone());
    harness.send(Message::Settings(SettingsMessage::Open)).await;
    let loaded = save::load(harness.app.engine().clone(), db).await;
    let loaded = SettingsMessage::Loaded(loaded.map(Box::new));
    harness.send(Message::Settings(loaded)).await;
    let status = harness.app.engine().update_status().await;
    (root, harness, status)
}

fn shown(status: UpdateStatus) -> Message {
    Message::Update(UpdateMsg::Status(Box::new(status)))
}

fn choose(value: &str) -> Message {
    Message::Settings(SettingsMessage::Edit(UPDATE_AUTO_KEY, value.to_owned()))
}

/// The automatic install's field and its lock as the dialog holds them.
fn auto(harness: &Harness) -> (Option<Field>, Option<String>) {
    let draft = harness
        .app
        .settings
        .as_ref()
        .and_then(|dialog| dialog.draft.as_ref())
        .expect("loaded");
    (
        draft.field(UPDATE_AUTO_KEY).cloned(),
        draft.locked(UPDATE_AUTO_KEY).map(str::to_owned),
    )
}

/// RC-100-07: at `unknown` "Install updates automatically" is locked with the installation's
/// reason and takes no choice; a portable installation takes it.
#[tokio::test]
async fn the_automatic_install_is_locked_with_its_reason_where_nothing_installs_itself() {
    let (_root, mut harness, status) = opened().await;
    assert_eq!(status.install_kind, "unknown");
    let code = status.install_reason.clone().expect("a reason");
    let (before, lock) = auto(&harness);
    assert_eq!(lock, None, "nothing locked before the status is read");

    harness.send(shown(status.clone())).await;
    let reason = t!(
        "update.page.auto_install_locked",
        reason = error_text(&code)
    );
    assert_eq!(auto(&harness), (before.clone(), Some(reason.clone())));
    harness.send(choose("when_idle")).await;
    assert_eq!(auto(&harness), (before, Some(reason)), "no choice taken");

    let portable = UpdateStatus {
        install_kind: "portable".to_owned(),
        install_reason: None,
        ..status
    };
    harness.send(shown(portable)).await;
    harness.send(choose("when_idle")).await;
    assert_eq!(
        auto(&harness),
        (Some(Field::Text("when_idle".into())), None)
    );
}

/// A package manager's installation never installs itself either: its reason is the lock's.
#[tokio::test]
async fn a_managers_installation_locks_it_with_the_managers_reason() {
    let (_root, mut harness, status) = opened().await;
    let scoop = UpdateStatus {
        install_kind: "scoop".to_owned(),
        install_reason: Some("update.kind_package_manager".to_owned()),
        install_command: Some("scoop update rcommander".to_owned()),
        ..status
    };
    harness.send(shown(scoop)).await;
    let reason = t!(
        "update.page.auto_install_locked",
        reason = error_text("update.kind_package_manager")
    );
    assert_eq!(auto(&harness).1, Some(reason));
}
