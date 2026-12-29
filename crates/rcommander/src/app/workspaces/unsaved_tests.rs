use rc_engine::{Outcome, Workspace};

use super::*;
use crate::app::{
    Message,
    harness::Harness,
    unsaved::{
        Answer,
        cases::{self, Case, answered, asks, opened},
    },
    workspaces::{calls::Then, fixtures::workspace, form::FormMsg},
};

fn list() -> Vec<Workspace> {
    vec![
        workspace(2, "Local", true),
        workspace(5, "Servers", false),
        workspace(9, "Web", false),
    ]
}

fn say(message: WsMsg) -> Message {
    Message::Workspaces(message)
}

impl Case for WorkspaceWindow {
    const STORED: &'static str = "Local";

    fn open(harness: &mut Harness) {
        known::set(list());
        let mut window = WorkspaceWindow::default();
        window.refresh(&list());
        harness.app.workspaces = Some(window);
    }

    fn typed(text: &str) -> Message {
        say(WsMsg::Form(FormMsg::Name(text.into())))
    }

    fn text(&self) -> String {
        self.form.as_ref().expect("a form").name.clone()
    }

    fn close() -> Message {
        say(WsMsg::Close)
    }

    fn number(&self) -> Option<u64> {
        self.form.as_ref()?.stored.number()
    }

    fn saved(number: u64, stored: bool) -> Message {
        let answer = if stored {
            Ok(Outcome::WslDistros {
                distros: Vec::new(),
            })
        } else {
            Err("workspace_name")
        };
        let then = Then::Saved {
            number,
            apply: false,
        };
        say(WsMsg::Answer(then, Box::new(answer)))
    }

    fn failed(&self) -> bool {
        self.note.as_ref().is_some_and(|(_, error)| *error)
    }
}

fn window(harness: &Harness) -> &WorkspaceWindow {
    WorkspaceWindow::of(&harness.app).expect("open")
}

#[tokio::test]
async fn changes_are_asked_about_before_they_go() {
    cases::whole_flow::<WorkspaceWindow>().await;
}

/// Another row, by a click or a key, and the panels taken as they are wait for the answer.
#[tokio::test]
async fn another_row_asks_first() {
    let (_root, mut harness) = opened::<WorkspaceWindow>(false).await;
    harness.send(WorkspaceWindow::typed("typed")).await;
    harness.send(say(WsMsg::Select(2))).await;
    assert_eq!(window(&harness).text(), "typed", "its own row");
    for step in [WsMsg::Select(5), WsMsg::Step(1), WsMsg::Capture] {
        harness.send(say(step.clone())).await;
        assert!(asks::<WorkspaceWindow>(&harness), "{step:?}");
        harness.press("Escape").await;
        assert_eq!(window(&harness).cursor, Some(2), "{step:?}");
        assert_eq!(window(&harness).text(), "typed", "{step:?}");
    }
    harness.send(say(WsMsg::Select(5))).await;
    harness.press("Enter").await;
    answered::<WorkspaceWindow>(&mut harness, true).await;
    assert_eq!(window(&harness).text(), "Servers");

    harness.send(WorkspaceWindow::typed("typed")).await;
    harness.send(say(WsMsg::Step(1))).await;
    harness.send(say(WsMsg::Unsaved(Answer::Discard))).await;
    assert_eq!(window(&harness).text(), "Web");
}

/// Typing in the filter narrows the list alone: the selection and the draft stay.
#[tokio::test]
async fn the_filter_leaves_a_changed_draft_alone() {
    let (_root, mut harness) = opened::<WorkspaceWindow>(false).await;
    harness.send(WorkspaceWindow::typed("typed")).await;
    for filter in ["serv", "nothing", ""] {
        harness.send(say(WsMsg::Filter(filter.into()))).await;
        assert!(!asks::<WorkspaceWindow>(&harness), "{filter}");
        assert_eq!(window(&harness).cursor, Some(2), "{filter}");
        assert_eq!(window(&harness).text(), "typed", "{filter}");
    }
    harness.send(say(WsMsg::Filter("nothing".into()))).await;
    harness.send(say(WsMsg::Step(1))).await;
    assert_eq!(window(&harness).text(), "typed", "no row to go to");
    harness.send(say(WsMsg::Listed(Ok(list())))).await;
    assert_eq!(window(&harness).text(), "typed", "nor does a list read");

    // Without changes the cursor follows the filter as before.
    harness.send(WorkspaceWindow::typed("Local")).await;
    harness.send(say(WsMsg::Filter("serv".into()))).await;
    assert_eq!(window(&harness).text(), "Servers");
}

/// The second click of a double click asks for the workspace to be applied, not only chosen.
#[tokio::test]
async fn a_double_click_waits_as_one() {
    let (_root, mut harness) = opened::<WorkspaceWindow>(false).await;
    harness.send(WorkspaceWindow::typed("typed")).await;
    harness.send(say(WsMsg::Select(5))).await;
    harness.send(say(WsMsg::Activate(5))).await;
    assert!(matches!(
        window(&harness).unsaved.as_ref().map(|asked| &asked.next),
        Some(Next::Step(WsMsg::Activate(5)))
    ));
    harness.send(say(WsMsg::Unsaved(Answer::Discard))).await;
    assert!(harness.app.workspaces.is_none(), "applied and closed");
}

/// Apply on the workspace's own row saves its changes first, as before.
#[tokio::test]
async fn applying_saves_without_asking() {
    let (_root, mut harness) = opened::<WorkspaceWindow>(false).await;
    harness.send(WorkspaceWindow::typed("typed")).await;
    harness.send(say(WsMsg::Activate(2))).await;
    assert!(!asks::<WorkspaceWindow>(&harness));
    assert!(window(&harness).saving());
}

/// A name the form refuses is not sent: the question goes, the reason shows.
#[tokio::test]
async fn a_refused_name_keeps_the_window() {
    let (_root, mut harness) = opened::<WorkspaceWindow>(false).await;
    harness.send(WorkspaceWindow::typed("  ")).await;
    harness.send(say(WsMsg::Close)).await;
    harness.press("Enter").await;
    assert!(!asks::<WorkspaceWindow>(&harness));
    assert!(!window(&harness).saving() && window(&harness).failed());
}

/// The question before a deletion takes no double click for its yes (RC-130-100).
#[tokio::test]
async fn the_delete_question_waits_for_a_click() {
    let (_root, mut harness) = opened::<WorkspaceWindow>(false).await;
    harness.send(say(WsMsg::Delete)).await;
    let shown = harness.app.workspaces_shown();
    let layer = crate::app::workspaces::layer(window(&harness), shown, crate::theme::tokens(false));
    let sent = crate::app::field_walk::settle_probe::waits(layer, "Delete").await;
    assert!(matches!(
        sent[..],
        [Message::Workspaces(WsMsg::Confirm(true))]
    ));
}
