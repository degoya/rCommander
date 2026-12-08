//! A dialog or the rename editor belongs to the folder it opened in: once the panel shows
//! another one (a click on `..`, the watcher, an MCP `cd`), OK works on nothing there.

use std::fs;

use rc_engine::{Command, CursorTarget, PanelId};

use super::FileOpsMsg;
use crate::app::{Message, harness::Harness};

/// `root/` with `b.txt` and `out/b.txt`; the left panel on `root`, the cursor on `b.txt`.
async fn setup() -> (tempfile::TempDir, Harness) {
    let root = tempfile::tempdir().expect("temp dir");
    fs::create_dir(root.path().join("out")).expect("mkdir");
    fs::write(root.path().join("b.txt"), b"b").expect("write");
    fs::write(root.path().join("out/b.txt"), b"b").expect("write");
    let mut harness = Harness::headless(root.path()).await;
    run(&mut harness, "b.txt", None).await;
    (root, harness)
}

/// The cursor to `name`, after the left panel went to `into` when given.
async fn run(harness: &mut Harness, name: &str, into: Option<&str>) {
    let engine = harness.app.engine().clone();
    if let Some(path) = into {
        let navigate = Command::Navigate {
            panel: Some(PanelId::Left),
            path: path.into(),
        };
        engine.dispatch(navigate).await.expect("navigated");
    }
    let cursor = Command::SetCursor {
        panel: Some(PanelId::Left),
        target: CursorTarget::Name(name.into()),
    };
    engine.dispatch(cursor).await.expect("cursor");
    harness.settle().await;
}

#[tokio::test]
async fn the_rename_editor_renames_nothing_once_the_panel_moved_on() {
    let (root, mut harness) = setup().await;
    harness.press("Shift+F6").await;
    harness
        .send(Message::FileOps(FileOpsMsg::RenameInput("c.txt".into())))
        .await;
    run(&mut harness, "b.txt", Some("out")).await;
    harness
        .send(Message::FileOps(FileOpsMsg::RenameSubmit))
        .await;
    harness.settle().await;
    assert!(harness.app.file_ops.rename.is_none());
    assert!(harness.app.engine().ops().jobs().is_empty());
    assert!(root.path().join("out/b.txt").exists() && !root.path().join("out/c.txt").exists());
}

#[tokio::test]
async fn the_delete_question_deletes_nothing_once_the_panel_moved_on() {
    let (root, mut harness) = setup().await;
    harness.press("F8").await;
    assert!(harness.app.file_ops.dialog.is_some());
    run(&mut harness, "b.txt", Some("out")).await;
    harness.press("Enter").await;
    harness.settle().await;
    let dialog = harness.app.file_ops.dialog.as_ref().expect("still open");
    assert_eq!(dialog.error, Some("folder_changed"));
    assert!(harness.app.engine().ops().jobs().is_empty());
    assert!(root.path().join("out/b.txt").exists() && root.path().join("b.txt").exists());
}
