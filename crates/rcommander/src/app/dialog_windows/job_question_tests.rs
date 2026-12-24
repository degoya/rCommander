//! The owner of each question a job asks (RC-120-70): the progress window of the job in the
//! foreground, whichever of the two windows is shown first, the main window for a job in the
//! background, another modal dialog's window over either; and that the question's window leaves
//! its owner before that one closes. The windows themselves need a display; these are their books.

use std::time::{Duration, Instant};

use iced::window;
use rc_engine::{EngineEvent, Failure, FileDialog, JobId, PanelId, Question as JobQuestion};

use super::super::questions::Question;
use crate::app::{
    Message,
    archive_ops::{ArchiveDialog, PasswordPrompt, Typed},
    dialog_windows::{DialogWindow, DialogWindowMsg, DialogWindows},
    file_ops::FileOpsMsg,
    harness::Harness,
};

/// The questions a job asks, each with its window.
const QUESTIONS: [DialogWindow; 3] = [
    DialogWindow::Conflict,
    DialogWindow::JobError,
    DialogWindow::Question(Question::ArchivePassword),
];

/// The app with the dialogs in windows of their own, its main window and a copy job, in the
/// foreground or not, that asks what `kind` shows; `key` pressed before the copy starts.
async fn asking_after(
    key: Option<&str>,
    kind: DialogWindow,
    background: bool,
) -> (tempfile::TempDir, Harness, window::Id, JobId) {
    let root = tempfile::tempdir().expect("temp dir");
    for side in ["left", "right"] {
        let dir = root.path().join(side);
        std::fs::create_dir(&dir).expect("mkdir");
        std::fs::write(dir.join("diff.txt"), side).expect("write");
    }
    let mut harness = Harness::open(&root.path().join("left"), &root.path().join("right")).await;
    let main = window::Id::unique();
    harness.app.dialog_windows = DialogWindows::new(main, Vec::new());
    harness.app.dialog_windows.hides = true;
    harness.send(Message::DialogWindows(true)).await;
    harness.press("ArrowDown").await;
    if let Some(key) = key {
        harness.press(key).await;
    }
    let copy = EngineEvent::FileDialog {
        panel: PanelId::Left,
        dialog: FileDialog::Copy,
    };
    harness.send(Message::Engine(copy)).await;
    harness
        .send(Message::FileOps(FileOpsMsg::Start { background }))
        .await;
    let engine = harness.app.engine().clone();
    let job = engine.ops().jobs().last().map(|job| job.id).expect("a job");
    for _ in 0..500 {
        if engine.ops().job(job).expect("known").question.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    harness.settle().await;
    let path = harness.app.pane(PanelId::Left).state.path.clone();
    let tracked = harness.app.file_ops.jobs.get_mut(job).expect("followed");
    assert!(tracked.snapshot.question.is_some(), "it asks");
    match kind {
        DialogWindow::Conflict => {}
        DialogWindow::JobError => {
            tracked.snapshot.question = Some(JobQuestion::Error(Failure {
                path,
                code: "access_denied".to_owned(),
                message: String::new(),
                target: None,
                said: None,
                reason: None,
            }));
        }
        _ => {
            tracked.snapshot.question = None;
            harness.app.archive = Some(ArchiveDialog::Password(PasswordPrompt {
                job: 1,
                archive: "a.zip".to_owned(),
                wrong: false,
                typed: Typed::default(),
            }));
        }
    }
    (root, harness, main, job)
}

pub(super) async fn asking(
    kind: DialogWindow,
    background: bool,
) -> (tempfile::TempDir, Harness, window::Id, JobId) {
    asking_after(None, kind, background).await
}

pub(super) fn id_of(harness: &Harness, kind: DialogWindow) -> window::Id {
    harness
        .app
        .dialog_windows
        .id_of(kind)
        .unwrap_or_else(|| panic!("a window for {kind:?}"))
}

/// The system's part for the window of `kind`: made ready and shown.
pub(super) async fn show(harness: &mut Harness, kind: DialogWindow) -> window::Id {
    let id = id_of(harness, kind);
    let since = Instant::now();
    let reused = false;
    for message in [
        DialogWindowMsg::Ready { id, since, reused },
        DialogWindowMsg::Shown { id, since, reused },
    ] {
        harness.send(Message::DialogWindow(message)).await;
    }
    id
}

/// The question's window and its owner, a small question's or a job's.
fn owner(harness: &Harness, kind: DialogWindow) -> Option<(window::Id, window::Id)> {
    let books = &harness.app.dialog_windows;
    if kind.is_question() {
        books.question_owner
    } else {
        books.job_question_owner
    }
}

/// Each question over the progress window, shown before it or after it: owned by it and on top.
#[tokio::test]
async fn the_progress_window_owns_each_question_of_its_job() {
    for kind in QUESTIONS {
        for question_first in [true, false] {
            let (_root, mut harness, main, _job) = asking(kind, false).await;
            let _ = harness.app.sync_dialog_windows();
            let progress = if question_first {
                let question = show(&mut harness, kind).await;
                assert_eq!(
                    owner(&harness, kind),
                    Some((question, main)),
                    "{kind:?}: no progress window yet"
                );
                show(&mut harness, DialogWindow::Progress).await
            } else {
                let progress = show(&mut harness, DialogWindow::Progress).await;
                show(&mut harness, kind).await;
                progress
            };
            // The update that booked the second window as shown.
            let _ = harness.app.sync_dialog_windows();
            if harness.app.dialog_windows.visible(kind).is_none() {
                // A small question's window is made anew over the other one.
                show(&mut harness, kind).await;
            }
            let question = id_of(&harness, kind);
            assert_eq!(
                owner(&harness, kind),
                Some((question, progress)),
                "{kind:?}, first: {question_first}"
            );
            assert_eq!(harness.app.dialog_windows.top(), Some(question), "{kind:?}");
        }
    }
}

/// A job in the background has no progress window: the main window owns its question, another
/// modal dialog's window while one is open.
#[tokio::test]
async fn the_main_window_owns_the_question_of_a_background_job() {
    for kind in QUESTIONS {
        let (_root, mut harness, main, _job) = asking(kind, true).await;
        let _ = harness.app.sync_dialog_windows();
        assert_eq!(
            harness.app.dialog_windows.id_of(DialogWindow::Progress),
            None
        );
        let question = show(&mut harness, kind).await;
        assert_eq!(owner(&harness, kind), Some((question, main)), "{kind:?}");
        assert_eq!(harness.app.dialog_windows.top(), Some(question));

        let (_root, mut harness, _main, _job) = asking_after(Some("Ctrl+N"), kind, true).await;
        let _ = harness.app.sync_dialog_windows();
        let quick = show(&mut harness, DialogWindow::QuickConnect).await;
        let question = show(&mut harness, kind).await;
        assert_eq!(owner(&harness, kind), Some((question, quick)), "{kind:?}");
    }
}

/// The job goes to the background while it asks: the question goes to the main window before the
/// progress window closes - Windows would destroy it with that one - and stays open.
#[tokio::test]
async fn the_question_leaves_a_progress_window_that_closes() {
    for kind in [DialogWindow::Conflict, DialogWindow::JobError] {
        let (_root, mut harness, main, job) = asking(kind, false).await;
        let _ = harness.app.sync_dialog_windows();
        let progress = show(&mut harness, DialogWindow::Progress).await;
        let question = show(&mut harness, kind).await;
        assert_eq!(owner(&harness, kind), Some((question, progress)));

        harness.app.file_ops.jobs.set_foreground(job, false);
        let _ = harness.app.sync_dialog_windows();
        let books = &harness.app.dialog_windows;
        assert_eq!(books.kind_of(progress), None, "closed");
        assert_eq!(books.visible(kind), Some(question), "the same window");
        assert_eq!(books.job_question_owner, Some((question, main)), "{kind:?}");
        assert!(books.modal_open(), "the main window stays locked");
    }
}

/// The progress window waits with closing while the question it owns is on its way to the screen.
#[tokio::test]
async fn a_progress_window_waits_for_the_question_being_shown() {
    let (_root, mut harness, _main, job) = asking(DialogWindow::Conflict, false).await;
    let _ = harness.app.sync_dialog_windows();
    let progress = show(&mut harness, DialogWindow::Progress).await;
    let id = id_of(&harness, DialogWindow::Conflict);
    let since = Instant::now();
    let reused = true;
    let ready = DialogWindowMsg::Ready { id, since, reused };
    let _ = harness.app.on_dialog_window(ready);
    harness.app.file_ops.jobs.set_foreground(job, false);
    let wanted = harness.app.wanted_windows();
    let closing = |harness: &Harness| harness.app.dialog_windows.difference(&wanted).1;
    assert!(closing(&harness).is_empty(), "the question is being shown");
    let shown = DialogWindowMsg::Shown { id, since, reused };
    let _ = harness.app.on_dialog_window(shown);
    assert_eq!(closing(&harness), [progress]);
}

/// The job ends with its question: both windows go, the question's first - kept hidden, owned by
/// no progress window -, and the next job's question takes it back under its own owner.
#[tokio::test]
async fn an_answered_question_is_kept_hidden_without_its_owner() {
    let (_root, mut harness, _main, job) = asking(DialogWindow::Conflict, false).await;
    let _ = harness.app.sync_dialog_windows();
    let question = show(&mut harness, DialogWindow::Conflict).await;
    show(&mut harness, DialogWindow::Progress).await;
    let _ = harness.app.sync_dialog_windows();

    let asked = harness
        .app
        .file_ops
        .jobs
        .get_mut(job)
        .expect("followed")
        .snapshot
        .question
        .take();
    harness.app.file_ops.jobs.set_foreground(job, false);
    let _ = harness.app.sync_dialog_windows();
    let books = &harness.app.dialog_windows;
    assert!(!books.modal_open(), "both closed");
    assert_eq!(books.job_question_owner, None);

    let tracked = harness.app.file_ops.jobs.get_mut(job).expect("followed");
    tracked.snapshot.question = asked;
    harness.app.file_ops.jobs.set_foreground(job, true);
    let _ = harness.app.sync_dialog_windows();
    let progress = show(&mut harness, DialogWindow::Progress).await;
    assert_eq!(
        show(&mut harness, DialogWindow::Conflict).await,
        question,
        "the same window"
    );
    assert_eq!(
        harness.app.dialog_windows.job_question_owner,
        Some((question, progress))
    );
}
