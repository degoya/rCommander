//! F5 to F8 and Shift+F6 while a panel moves (RC-130-95): what OK works on is in the folder the
//! dialog was opened over, and the target is the place its text names, wherever the other panel
//! went.

use std::path::Path;

use rc_engine::{Command, CursorTarget, JobKind, PanelId, VfsPath};
use tempfile::TempDir;

use super::FileOpsMsg;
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
    let cursor = Command::SetCursor {
        panel: Some(LEFT),
        target: CursorTarget::Name("same.txt".into()),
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

async fn send(harness: &mut Harness, message: FileOpsMsg) {
    harness.send(Message::FileOps(message)).await;
}

fn kinds(harness: &Harness) -> Vec<JobKind> {
    let jobs = harness.app.engine().ops().jobs();
    jobs.into_iter().map(|job| job.kind).collect()
}

/// The one job copies or moves `a/same.txt` into `target`.
fn assert_goes_into(harness: &Harness, root: &Path, target: &Path) {
    let kinds = kinds(harness);
    let [
        JobKind::Copy {
            sources,
            target: to,
        }
        | JobKind::Move {
            sources,
            target: to,
        },
    ] = kinds.as_slice()
    else {
        panic!("one copy or move, got {kinds:?}");
    };
    assert_eq!(sources, &[VfsPath::local(root.join("a").join("same.txt"))]);
    assert_eq!(to, &VfsPath::local(target));
}

/// The engine's panel moved after OK, before the window heard of it: nothing is done to the file
/// of the same name there.
#[tokio::test]
async fn a_move_after_ok_reaches_no_file_of_the_new_folder() {
    for keys in ["F5", "F6", "Shift+F5", "F8", "Shift+F8"] {
        let (root, mut harness) = setup().await;
        harness.press(keys).await;
        assert!(harness.app.file_ops.dialog.is_some(), "{keys}");
        go(&harness, LEFT, "../b").await;
        harness.press("Enter").await;
        assert_eq!(kinds(&harness), [], "{keys}");
        assert!(root.path().join("b/same.txt").is_file(), "{keys}");
    }
}

/// As above for the rename editor, whose name is typed before the panel moves.
#[tokio::test]
async fn a_move_after_enter_renames_no_file_of_the_new_folder() {
    let (root, mut harness) = setup().await;
    harness.press("Shift+F6").await;
    send(&mut harness, FileOpsMsg::RenameInput("new.txt".into())).await;
    go(&harness, LEFT, "../b").await;
    send(&mut harness, FileOpsMsg::RenameSubmit).await;
    assert_eq!(kinds(&harness), []);
    assert!(root.path().join("b/same.txt").is_file());
}

/// F7's folder is made where the dialog was opened.
#[tokio::test]
async fn a_move_after_ok_makes_the_folder_where_the_dialog_was_opened() {
    let (root, mut harness) = setup().await;
    harness.press("F7").await;
    send(&mut harness, FileOpsMsg::Input("new".into())).await;
    go(&harness, LEFT, "../b").await;
    harness.press("Enter").await;
    let path = VfsPath::local(root.path().join("a").join("new"));
    assert_eq!(kinds(&harness), [JobKind::Mkdir { path }]);
}

/// The full path the dialog offers, and one typed: the copy goes exactly there, also when the
/// other panel shows another folder by then.
#[tokio::test]
async fn a_full_path_stands_wherever_the_other_panel_went() {
    for keys in ["F5", "F6"] {
        for typed in [None, Some("typed")] {
            let (root, mut harness) = setup().await;
            harness.press(keys).await;
            let target = root.path().join(typed.unwrap_or("out"));
            if typed.is_some() {
                let text = format!("{}{}", target.display(), std::path::MAIN_SEPARATOR);
                send(&mut harness, FileOpsMsg::Input(text)).await;
            }
            go(&harness, RIGHT, "../far").await;
            harness.settle().await;
            harness.press("Enter").await;
            assert_goes_into(&harness, root.path(), &target);
        }
    }
}

/// A relative target is the source folder's, as in Total Commander: the other panel has no part.
#[tokio::test]
async fn a_relative_target_is_below_the_source_folder() {
    for keys in ["F5", "F6"] {
        let (root, mut harness) = setup().await;
        harness.press(keys).await;
        let text = format!("new{}", std::path::MAIN_SEPARATOR);
        send(&mut harness, FileOpsMsg::Input(text)).await;
        go(&harness, RIGHT, "../far").await;
        harness.settle().await;
        harness.press("Enter").await;
        assert_goes_into(&harness, root.path(), &root.path().join("a").join("new"));
    }
}

/// The other panel went into an archive, another file system: the offered path is the folder it
/// showed.
#[tokio::test]
async fn the_offered_path_stands_when_the_other_panel_is_on_another_file_system() {
    let (root, mut harness) = setup().await;
    let fixture =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../rc-vfs/tests/fixtures/archives/tree.zip");
    std::fs::copy(fixture, root.path().join("far").join("box.zip")).expect("copy");
    harness.press("F5").await;
    go(&harness, RIGHT, "../far/box.zip").await;
    harness.settle().await;
    let shown = &harness.app.pane(RIGHT).state.path;
    assert_ne!(shown.backend, rc_engine::BackendId::Local);
    harness.press("Enter").await;
    assert_goes_into(&harness, root.path(), &root.path().join("out"));
}

/// The refusal stays: a second Enter goes through no more than the first.
#[tokio::test]
async fn a_second_enter_is_refused_as_well() {
    for keys in ["F5", "F6", "F7", "F8"] {
        let (_root, mut harness) = setup().await;
        harness.press(keys).await;
        go(&harness, LEFT, "../b").await;
        harness.settle().await;
        for _ in 0..2 {
            harness.press("Enter").await;
            let dialog = harness.app.file_ops.dialog.as_ref().expect("still open");
            assert_eq!(dialog.error, Some("folder_changed"), "{keys}");
            assert_eq!(kinds(&harness), [], "{keys}");
        }
    }
}
