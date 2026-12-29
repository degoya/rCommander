//! F8 and Shift+F8 over a duplicate result through `apply`, against a real engine (RC-130-53):
//! with a copy left the delete runs as ever; without one the question opens, Cancel is its
//! default, and "Delete anyway" sends exactly what was asked.

use std::{fs, path::PathBuf, time::Duration};

use iced::{Element, keyboard::key::Named, widget::Space};
use rc_engine::{Command, DeleteMode, FileDialog, JobKind, PanelId};
use tempfile::TempDir;

use crate::{
    app::{
        Effect, Message,
        field_walk::probe::{Screen, kinds, press_on, walk_round},
        file_ops::FileOpsMsg,
        harness::{self, Harness},
    },
    theme::{self, focus::Kind},
};

/// `a/x.txt` and `b/x.txt`, copies of each other, fed to the left panel as a duplicate result;
/// `selected` of the two are selected.
async fn fed(selected: &[&str]) -> (TempDir, Harness) {
    let root = harness::tree(&[("a/x.txt", "x"), ("b/x.txt", "x")]);
    let mut harness = Harness::with_db(root.path()).await;
    let engine = harness.app.engine().clone();
    let full = |name: &str| root.path().join(name).display().to_string();
    let feed = Command::FeedPaths {
        panel: Some(PanelId::Left),
        root: None,
        paths: vec![full("a/x.txt"), full("b/x.txt")],
        groups: vec![0, 0],
        seen: Vec::new(),
    };
    engine.dispatch(feed).await.expect("feed");
    for _ in 0..500 {
        let state = engine.panel(PanelId::Left);
        if state.flat.is_some_and(|flat| !flat.loading) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let select = Command::ToggleSelection {
        panel: Some(PanelId::Left),
        names: selected.iter().map(|folder| name(folder)).collect(),
    };
    engine.dispatch(select).await.expect("select");
    harness.settle().await;
    (root, harness)
}

/// `x.txt` of `folder` as the flat view names it.
fn name(folder: &str) -> String {
    PathBuf::from(folder).join("x.txt").display().to_string()
}

/// Every job there is runs to its end.
async fn finished(harness: &mut Harness) {
    let engine = harness.app.engine().clone();
    for job in engine.ops().jobs() {
        tokio::time::timeout(Duration::from_secs(20), engine.ops().wait(job.id))
            .await
            .expect("in time")
            .expect("known");
    }
    harness.settle().await;
}

fn asked(harness: &Harness) -> bool {
    let dialog = harness.app.file_ops.dialog.as_ref();
    dialog.is_some_and(|dialog| dialog.last_copies.is_some())
}

#[tokio::test]
async fn with_a_copy_left_nothing_more_is_asked() {
    let (root, mut harness) = fed(&["a"]).await;
    harness.press("Shift+F8").await;
    harness.press("Enter").await;
    assert!(!asked(&harness));
    finished(&mut harness).await;
    assert!(!root.path().join("a/x.txt").exists());
    assert!(root.path().join("b/x.txt").exists());
}

#[tokio::test]
async fn the_last_copies_are_asked_about_and_cancel_is_the_default() {
    let (root, mut harness) = fed(&["a", "b"]).await;
    for (key, kind) in [
        ("F8", FileDialog::Delete),
        ("Shift+F8", FileDialog::DeletePermanent),
    ] {
        for answer in ["Enter", "Escape", "F2"] {
            harness.press(key).await;
            harness.press("Enter").await;
            assert!(asked(&harness), "{key}");
            let dialog = harness.app.file_ops.dialog.clone().expect("the question");
            assert_eq!(dialog.kind, kind, "{key}");
            let question = dialog.last_copies.expect("the question");
            assert_eq!(question.groups, 1);
            assert_eq!(question.names, [name("a")]);
            harness.press(answer).await;
            // F2 queues nothing here: the question stays.
            assert_eq!(asked(&harness), answer == "F2", "{key} {answer}");
            if asked(&harness) {
                harness.press("Escape").await;
            }
        }
    }
    assert!(harness.app.engine().ops().jobs().is_empty(), "nothing sent");
    assert!(root.path().join("a/x.txt").exists() && root.path().join("b/x.txt").exists());
}

/// "Delete anyway" is the refused command with the flag, whatever is selected by then.
#[tokio::test]
async fn delete_anyway_sends_what_was_asked() {
    let (root, mut harness) = fed(&["a", "b"]).await;
    let engine = harness.app.engine().clone();
    harness.press("Shift+F8").await;
    // F2: into the queue list, not at once.
    harness.press("F2").await;
    assert!(asked(&harness));
    let clear = Command::ToggleSelection {
        panel: Some(PanelId::Left),
        names: vec![name("a"), name("b")],
    };
    engine.dispatch(clear).await.expect("deselect");
    harness.settle().await;

    // The OK of the delete question before is no answer to this one.
    let ok = FileOpsMsg::Start { background: false };
    assert!(harness.app.apply(Message::FileOps(ok)).is_empty());
    assert!(asked(&harness));
    let anyway = FileOpsMsg::DeleteAnyway;
    let effects = harness.app.apply(Message::FileOps(anyway));
    let [Effect::Ops(submit)] = &effects[..] else {
        panic!("one command: {}", effects.len());
    };
    assert!(submit.background, "as it was asked");
    let Command::OpsDelete(request) = &submit.command else {
        panic!("a delete: {:?}", submit.command);
    };
    assert_eq!(request.sources, [name("a"), name("b")]);
    assert_eq!(request.mode, DeleteMode::Permanent);
    assert_eq!(request.queue, Some(rc_engine::DEFAULT_LIST));
    assert!(request.delete_last_copies);
    assert!(!asked(&harness), "the question is over");

    let done = submit.clone().run(engine.clone()).await;
    assert!(done.last_copies.is_none());
    finished(&mut harness).await;
    assert!(!root.path().join("a/x.txt").exists() && !root.path().join("b/x.txt").exists());
    let jobs = engine.ops().jobs();
    assert!(
        jobs.iter()
            .all(|job| matches!(job.kind, JobKind::Delete { .. })),
        "{jobs:?}"
    );
}

/// The panel shows another folder by the time of the answer: the names mean other files there.
#[tokio::test]
async fn delete_anyway_does_nothing_in_another_folder() {
    let (root, mut harness) = fed(&["a", "b"]).await;
    fs::write(root.path().join("b/keep.txt"), "k").expect("write");
    harness.press("Shift+F8").await;
    harness.press("Enter").await;
    assert!(asked(&harness));
    let away = Command::Navigate {
        panel: Some(PanelId::Left),
        path: root.path().join("b").display().to_string(),
    };
    harness.app.engine().dispatch(away).await.expect("navigate");
    harness.settle().await;
    let anyway = FileOpsMsg::DeleteAnyway;
    harness.send(Message::FileOps(anyway)).await;
    let dialog = harness.app.file_ops.dialog.as_ref().expect("still asked");
    assert_eq!(dialog.error, Some("folder_changed"));
    assert!(harness.app.engine().ops().jobs().is_empty());
}

#[tokio::test]
async fn the_question_walks_cancel_and_delete_anyway() {
    let (_root, mut harness) = fed(&["a", "b"]).await;
    harness.press("F8").await;
    harness.press("Enter").await;
    let layer = || {
        let base: Element<'_, Message> = Space::new().width(iced::Fill).height(iced::Fill).into();
        harness.app.file_ops_layer(base, theme::tokens(false))
    };
    crate::app::field_walk::settle_probe::waits(layer(), "Delete anyway").await;
    let layer = layer();
    let mut screen = Screen::new(layer).await;
    let stops = walk_round(&mut screen, "last copies");
    assert_eq!(kinds(&stops), [Some(Kind::Button); 2]);
    assert!(stops[0].text.contains("Cancel"), "{stops:?}");
    assert_eq!(stops[1].letter, Some('d'), "its mnemonic");
    assert_eq!(screen.loose_buttons(), 1, "only the head's X");
    let cancel = press_on(&mut screen, "Cancel", Named::Enter);
    assert!(matches!(cancel[..], [Message::FileOps(FileOpsMsg::Close)]));
    let delete = press_on(&mut screen, "Delete anyway", Named::Enter);
    assert!(matches!(
        delete[..],
        [Message::FileOps(FileOpsMsg::DeleteAnyway)]
    ));
}
