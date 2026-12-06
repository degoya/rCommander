//! The delete question and the ignore list through `apply` (RC-100-92): F8 on a folder holding
//! entries the list hides names how many go along.

use std::fs;

use rc_engine::{
    Command, CursorTarget, FileDialog, PanelId,
    ignore_list::{IGNORE_ENABLED_KEY, IGNORE_ENTRIES_KEY},
};

use super::count;
use crate::app::{Message, harness::Harness};

/// Runs `command` on the engine and lets the app see what it announced.
async fn run(harness: &mut Harness, command: Command) {
    harness
        .app
        .engine()
        .dispatch(command)
        .await
        .expect("dispatched");
    harness.settle().await;
}

fn setting(key: &str, value: serde_json::Value) -> Command {
    Command::SetSetting {
        key: key.into(),
        value,
    }
}

/// A count for other names - a question opened before - changes nothing; the count for the
/// open question's names shows in it.
#[tokio::test]
async fn f8_names_what_the_ignore_list_hides_below_the_folder() {
    let root = tempfile::tempdir().expect("temp dir");
    fs::create_dir_all(root.path().join("docs/sub")).expect("mkdir");
    fs::write(root.path().join("docs/a.bak"), b"x").expect("write");
    fs::write(root.path().join("docs/sub/b.bak"), b"x").expect("write");
    fs::write(root.path().join("docs/c.txt"), b"x").expect("write");
    fs::write(root.path().join("free.txt"), b"x").expect("write");
    let mut harness = Harness::with_db(root.path()).await;
    let engine = harness.app.engine().clone();
    run(
        &mut harness,
        setting(IGNORE_ENTRIES_KEY, serde_json::json!("*.bak")),
    )
    .await;
    run(
        &mut harness,
        setting(IGNORE_ENABLED_KEY, serde_json::json!(true)),
    )
    .await;
    let cursor = Command::SetCursor {
        panel: Some(PanelId::Left),
        target: CursorTarget::Name("docs".into()),
    };
    run(&mut harness, cursor).await;
    harness.press("F8").await;
    let dialog = harness.app.file_ops.dialog.clone().expect("the question");
    assert!(matches!(
        dialog.kind,
        FileDialog::Delete | FileDialog::DeletePermanent
    ));
    assert_eq!(dialog.names(), ["docs"]);
    assert_eq!(dialog.ignored, 0, "not counted yet");

    let stale = count(engine.clone(), PanelId::Left, vec!["free.txt".into()]).await;
    harness.send(Message::FileOps(stale)).await;
    let dialog = harness.app.file_ops.dialog.clone().expect("the question");
    assert_eq!(dialog.ignored, 0, "another question's count");

    let counted = count(engine, PanelId::Left, dialog.names().to_vec()).await;
    harness.send(Message::FileOps(counted)).await;
    let dialog = harness.app.file_ops.dialog.clone().expect("the question");
    assert_eq!(dialog.ignored, 2, "a.bak and sub/b.bak");
    harness.press("Escape").await;
    assert!(harness.app.file_ops.dialog.is_none());
    run(
        &mut harness,
        setting(IGNORE_ENABLED_KEY, serde_json::json!(false)),
    )
    .await;
}
