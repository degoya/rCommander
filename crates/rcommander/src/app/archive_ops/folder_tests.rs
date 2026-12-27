//! An archive dialog belongs to the folders it opened over: once a panel shows another one (the
//! watcher, an MCP `cd`), OK works on nothing there.

use rc_engine::{Command, CursorTarget, JobOptions, Outcome, PackSettings, PanelId};
use tempfile::TempDir;

use super::{ArchiveDialog, ArchiveMsg};
use crate::app::{
    Message,
    harness::{Harness, tree},
};

const LEFT: PanelId = PanelId::Left;
const RIGHT: PanelId = PanelId::Right;

/// `a/` and `b/`, each with a `same.txt`, and the empty `out/` and `far/`; the left panel on `a`
/// with the cursor on the file, the right one on `out`.
async fn setup() -> (TempDir, Harness) {
    let root = tree(&[
        ("a/same.txt", "of a"),
        ("b/same.txt", "of b"),
        ("out/", ""),
        ("far/", ""),
    ]);
    let mut harness = Harness::open(&root.path().join("a"), &root.path().join("out")).await;
    cursor(&harness, LEFT, "same.txt").await;
    harness.settle().await;
    (root, harness)
}

/// `out/box.zip` with `a/` and `b/` in it, the right panel in its folder `a`.
async fn with_archive() -> (TempDir, Harness) {
    let (root, mut harness) = setup().await;
    let engine = harness.app.engine().clone();
    let names = ["a", "b"].map(|name| root.path().join(name).display().to_string());
    let packed = engine
        .dispatch(Command::ArchivePack {
            panel: Some(LEFT),
            sources: names.to_vec(),
            target: Some("box.zip".into()),
            settings: PackSettings::default(),
            options: JobOptions::default(),
        })
        .await
        .expect("queued");
    let Outcome::Job(job) = packed else {
        panic!("a job");
    };
    engine.ops().wait(job.id).await.expect("packed");
    go(&harness, RIGHT, "box.zip").await;
    go(&harness, RIGHT, "a").await;
    cursor(&harness, RIGHT, "same.txt").await;
    harness.settle().await;
    (root, harness)
}

async fn cursor(harness: &Harness, panel: PanelId, name: &str) {
    let command = Command::SetCursor {
        panel: Some(panel),
        target: CursorTarget::Name(name.into()),
    };
    let engine = harness.app.engine();
    engine.dispatch(command).await.expect("cursor");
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

async fn send(harness: &mut Harness, message: ArchiveMsg) {
    harness.send(Message::Archive(message)).await;
}

fn jobs(harness: &Harness) -> usize {
    harness.app.engine().ops().jobs().len()
}

/// No job beside the `before` that were there, and the dialog is still open and says why.
fn assert_refused(harness: &Harness, before: usize) {
    let jobs = harness.app.engine().ops().jobs();
    let kinds: Vec<_> = jobs.iter().map(|job| &job.kind).collect();
    assert_eq!(jobs.len(), before, "{kinds:?}");
    let error = match &harness.app.archive {
        Some(ArchiveDialog::Pack(pack)) => pack.error,
        Some(ArchiveDialog::Extract(extract)) => extract.error,
        Some(ArchiveDialog::Delete(prompt)) => prompt.error,
        other => panic!("the dialog stays, got {other:?}"),
    };
    assert_eq!(error, Some("folder_changed"));
}

#[tokio::test]
async fn packing_takes_nothing_from_another_folder() {
    let (_root, mut harness) = setup().await;
    harness.press("Alt+F5").await;
    go(&harness, LEFT, "../b").await;
    harness.settle().await;
    harness.press("Enter").await;
    send(&mut harness, ArchiveMsg::Checked(false)).await;
    assert_refused(&harness, 0);
}

/// The panel moves while the window looks whether the archive exists.
#[tokio::test]
async fn packing_checks_again_after_the_look_at_the_archive() {
    let (_root, mut harness) = setup().await;
    harness.press("Alt+F5").await;
    harness.press("Enter").await;
    go(&harness, LEFT, "../b").await;
    harness.settle().await;
    send(&mut harness, ArchiveMsg::Checked(false)).await;
    assert_refused(&harness, 0);
}

/// The panel moves while the second question is open.
#[tokio::test]
async fn packing_deletes_no_sources_in_another_folder() {
    let (root, mut harness) = setup().await;
    harness.press("Alt+Shift+F5").await;
    harness.press("Enter").await;
    send(&mut harness, ArchiveMsg::Checked(false)).await;
    go(&harness, LEFT, "../b").await;
    harness.settle().await;
    harness.press("Enter").await;
    assert_refused(&harness, 0);
    assert!(root.path().join("b/same.txt").is_file());
}

#[tokio::test]
async fn packing_writes_a_relative_name_into_no_other_folder() {
    let (_root, mut harness) = setup().await;
    harness.press("Alt+F5").await;
    send(&mut harness, ArchiveMsg::Name("new.zip".into())).await;
    go(&harness, RIGHT, "../far").await;
    harness.settle().await;
    harness.press("Enter").await;
    send(&mut harness, ArchiveMsg::Checked(false)).await;
    assert_refused(&harness, 0);
}

#[tokio::test]
async fn unpacking_takes_nothing_from_another_folder() {
    let (_root, mut harness) = setup().await;
    harness.press("Alt+F9").await;
    go(&harness, LEFT, "../b").await;
    harness.settle().await;
    harness.press("Enter").await;
    assert_refused(&harness, 0);
}

#[tokio::test]
async fn unpacking_writes_a_relative_target_into_no_other_folder() {
    let (_root, mut harness) = setup().await;
    harness.press("Alt+F9").await;
    send(&mut harness, ArchiveMsg::Target("new".into())).await;
    go(&harness, RIGHT, "../far").await;
    harness.settle().await;
    harness.press("Enter").await;
    assert_refused(&harness, 0);
}

#[tokio::test]
async fn adding_takes_nothing_from_another_folder() {
    let (_root, mut harness) = with_archive().await;
    let before = jobs(&harness);
    harness.press("F5").await;
    go(&harness, LEFT, "../b").await;
    harness.settle().await;
    harness.press("Enter").await;
    assert_refused(&harness, before);
}

/// The other panel goes to another folder of the archive.
#[tokio::test]
async fn adding_puts_nothing_into_another_place() {
    let (_root, mut harness) = with_archive().await;
    let before = jobs(&harness);
    harness.press("F5").await;
    go(&harness, RIGHT, "../b").await;
    harness.settle().await;
    harness.press("Enter").await;
    assert_refused(&harness, before);
}

#[tokio::test]
async fn deleting_in_an_archive_takes_nothing_from_another_folder() {
    let (_root, mut harness) = with_archive().await;
    let switch = Command::SwitchActivePanel { panel: Some(RIGHT) };
    let engine = harness.app.engine().clone();
    engine.dispatch(switch).await.expect("the right panel");
    harness.settle().await;
    let before = jobs(&harness);
    harness.press("F8").await;
    go(&harness, RIGHT, "../b").await;
    harness.settle().await;
    harness.press("Enter").await;
    assert_refused(&harness, before);
}

/// The engine's panel moved and the window has not heard of it: the command carries its folders.
#[tokio::test]
async fn a_move_the_window_has_not_heard_of_is_refused_by_the_engine() {
    for keys in ["Alt+F9", "F5"] {
        let (_root, mut harness) = with_archive().await;
        let before = jobs(&harness);
        harness.press(keys).await;
        go(&harness, LEFT, "../b").await;
        harness.press("Enter").await;
        assert!(harness.app.archive.is_none(), "{keys}");
        assert_eq!(jobs(&harness), before, "{keys}");
    }
}

/// The names of a flat view are paths below the panel's folder, which stays the same.
#[tokio::test]
async fn unpacking_from_a_flat_view_goes_on() {
    let (root, mut harness) = setup().await;
    let engine = harness.app.engine().clone();
    go(&harness, LEFT, "..").await;
    let flat = Command::BranchView {
        panel: Some(LEFT),
        selection: false,
        show: Some(true),
    };
    engine.dispatch(flat).await.expect("flat");
    let below = format!("a{}same.txt", std::path::MAIN_SEPARATOR);
    // The view fills while it reads.
    for _ in 0..500 {
        let entries = engine.panel(LEFT).entries;
        if entries.iter().any(|entry| entry.name == below) {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    cursor(&harness, LEFT, &below).await;
    harness.settle().await;
    harness.press("Alt+F9").await;
    harness.press("Enter").await;
    assert!(harness.app.archive.is_none());
    let job = engine.ops().jobs().pop().expect("a job");
    let rc_engine::JobKind::Extract { archives, .. } = &job.kind else {
        panic!("unpacking, got {:?}", job.kind);
    };
    assert_eq!(archives[0].path, root.path().join("a").join("same.txt"));
}
