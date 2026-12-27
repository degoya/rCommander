//! A checksum, split or combine dialog belongs to the folders it opened over: once a panel shows
//! another one, OK works on nothing there.

use rc_engine::{ChecksumDialog, Command, CursorTarget, EngineEvent, JobKind, PanelId, VfsPath};
use tempfile::TempDir;

use super::{ChecksumMsg, ChecksumWindow};
use crate::app::{
    Message,
    harness::{Harness, tree},
};

const LEFT: PanelId = PanelId::Left;
const RIGHT: PanelId = PanelId::Right;

/// `a/` and `b/`, each with a `same.001`, and the empty `out/` and `far/`; the left panel on `a`
/// with the cursor on the file, the right one on `out`.
async fn setup() -> (TempDir, Harness) {
    let root = tree(&[
        ("a/same.001", "of a"),
        ("b/same.001", "of b"),
        ("out/", ""),
        ("far/", ""),
    ]);
    let mut harness = Harness::open(&root.path().join("a"), &root.path().join("out")).await;
    let cursor = Command::SetCursor {
        panel: Some(LEFT),
        target: CursorTarget::Name("same.001".into()),
    };
    let engine = harness.app.engine().clone();
    engine.dispatch(cursor).await.expect("cursor");
    harness.settle().await;
    (root, harness)
}

/// `panel` goes to `path` in the engine; the window hears of it with the next `settle`.
async fn go(harness: &Harness, panel: PanelId, path: &str) {
    let command = Command::Navigate {
        panel: Some(panel),
        path: path.into(),
    };
    let engine = harness.app.engine();
    engine.dispatch(command).await.expect("navigated");
}

async fn open(harness: &mut Harness, dialog: ChecksumDialog) {
    let event = EngineEvent::ChecksumDialog {
        panel: LEFT,
        dialog,
    };
    harness.send(Message::Engine(event)).await;
}

fn assert_refused(harness: &Harness) {
    let jobs = harness.app.engine().ops().jobs();
    let kinds: Vec<_> = jobs.iter().map(|job| &job.kind).collect();
    assert!(kinds.is_empty(), "{kinds:?}");
    let error = match &harness.app.checksum {
        Some(ChecksumWindow::Create(create)) => create.error,
        Some(ChecksumWindow::Split(split)) => split.error,
        Some(ChecksumWindow::Combine(combine)) => combine.error,
        other => panic!("the dialog stays, got {other:?}"),
    };
    assert_eq!(error, Some("folder_changed"));
}

const FORMS: [ChecksumDialog; 3] = [
    ChecksumDialog::Create,
    ChecksumDialog::Split,
    ChecksumDialog::Combine,
];

#[tokio::test]
async fn no_dialog_takes_a_file_of_another_folder() {
    for form in FORMS {
        let (_root, mut harness) = setup().await;
        open(&mut harness, form).await;
        assert!(harness.app.checksum.is_some(), "{form:?}");
        go(&harness, LEFT, "../b").await;
        harness.settle().await;
        harness.press("Enter").await;
        assert_refused(&harness);
    }
}

#[tokio::test]
async fn a_relative_target_goes_into_no_other_folder() {
    for form in [ChecksumDialog::Split, ChecksumDialog::Combine] {
        let (_root, mut harness) = setup().await;
        open(&mut harness, form).await;
        let target = Message::Checksum(ChecksumMsg::Target("new".into()));
        harness.send(target).await;
        go(&harness, RIGHT, "../far").await;
        harness.settle().await;
        harness.press("Enter").await;
        assert_refused(&harness);
    }
}

/// What goes beside the file asks nothing of the other panel.
#[tokio::test]
async fn beside_the_file_the_other_panel_may_move() {
    for form in FORMS {
        let (_root, mut harness) = setup().await;
        open(&mut harness, form).await;
        let target = Message::Checksum(ChecksumMsg::Target(String::new()));
        harness.send(target).await;
        go(&harness, RIGHT, "../far").await;
        harness.settle().await;
        harness.press("Enter").await;
        assert_eq!(harness.app.engine().ops().jobs().len(), 1, "{form:?}");
    }
}

/// A check has no dialog: it is for the file the window showed when it was asked for.
#[tokio::test]
async fn a_check_is_for_the_file_the_window_showed() {
    let (root, mut harness) = setup().await;
    go(&harness, LEFT, "../b").await;
    open(&mut harness, ChecksumDialog::Verify).await;
    let job = harness.app.engine().ops().jobs().pop().expect("a job");
    let shown = root.path().join("a").join("same.001");
    assert!(
        matches!(&job.kind, JobKind::ChecksumVerify { file } if *file == VfsPath::local(&shown)),
        "{:?}",
        job.kind
    );
}
