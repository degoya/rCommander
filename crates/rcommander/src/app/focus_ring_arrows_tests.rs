//! The arrows between a dialog's buttons (RC-130-90), pressed as the window delivers them: they
//! walk every answer of the conflict question and never press one; a question without the ring
//! gets it on its safe answer; a text field, a list of options and the trust questions keep the
//! arrows from the buttons.

use std::time::Duration;

use iced::{Element, Length::Fill, keyboard::key::Named, widget::Space};
use rc_engine::{
    CommandClass, ConflictChoice, ErrorChoice, Failure, JobId, McpAsk, Question, VfsPath,
};

use super::{
    probe::{Screen, Seen, beside_a_file, first_of, two_trees},
    ring_unasked_tests::rested,
};
use crate::{
    app::{
        Message,
        file_ops::{FileOpsMsg, SAFE_ID},
        harness::{Harness, headless_engine},
        mcp_confirm,
    },
    theme::{self, focus::Kind},
};

pub const ARROWS: [Named; 4] = [
    Named::ArrowLeft,
    Named::ArrowRight,
    Named::ArrowUp,
    Named::ArrowDown,
];

pub fn file_ops_layer(harness: &Harness) -> Element<'_, Message> {
    // As large as the window: over an empty base every button measures nothing and no row is apart.
    let base: Element<'_, Message> = Space::new().width(Fill).height(Fill).into();
    harness.app.file_ops_layer(base, theme::tokens(false))
}

/// `key` moves the ring to a stop and does nothing else.
pub fn go(screen: &mut Screen<'_>, key: Named) -> usize {
    let (messages, taken) = screen.press(key);
    assert!(taken, "{key:?} is the ring's");
    assert!(messages.is_empty(), "{key:?} answers nothing: {messages:?}");
    screen.at().expect("a stop has the ring")
}

/// `key` is not the ring's: it stays where it is, and the dialog gets the key.
fn stays(screen: &mut Screen<'_>, key: Named) {
    let before = screen.at();
    let (messages, taken) = screen.press(key);
    assert!(!taken && messages.is_empty(), "{key:?}: {messages:?}");
    assert_eq!(screen.at(), before, "{key:?}");
}

fn at(stops: &[Seen], label: &str) -> usize {
    stops
        .iter()
        .position(|seen| seen.kind == Some(Kind::Button) && seen.text.contains(label))
        .unwrap_or_else(|| panic!("no button {label} in {stops:?}"))
}

/// F5 onto a file the other side has, until its question is open; the job's number.
pub async fn conflict(harness: &mut Harness) -> JobId {
    harness.press("F5").await;
    harness
        .send(Message::FileOps(FileOpsMsg::Start { background: false }))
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
    assert!(harness.app.file_ops.jobs.asking().is_some(), "the conflict");
    job
}

pub async fn cancel(harness: &mut Harness, job: JobId) {
    harness
        .send(Message::FileOps(FileOpsMsg::Conflict {
            job,
            question: 1,
            choice: ConflictChoice::Cancel,
            for_all: false,
        }))
        .await;
}

pub fn skips(messages: &[Message]) -> bool {
    matches!(
        messages,
        [Message::FileOps(FileOpsMsg::Conflict {
            choice: ConflictChoice::Skip,
            for_all: false,
            ..
        })]
    )
}

#[tokio::test]
async fn the_arrows_reach_every_answer_of_the_conflict_question() {
    let (_root, mut harness) = two_trees().await;
    let job = conflict(&mut harness).await;
    {
        let mut screen = Screen::new(file_ops_layer(&harness)).await;
        rested(&mut screen);
        let stops = screen.stops();
        let buttons: Vec<usize> = (0..stops.len())
            .filter(|at| stops[*at].kind == Some(Kind::Button))
            .collect();
        assert_eq!(buttons.len() + 1, stops.len(), "all but the new name");
        // Right: every button in reading order, past the text field, and round the end.
        screen.focus(SAFE_ID);
        let skip = screen.at().expect("Skip");
        let from = buttons.iter().position(|at| *at == skip).expect("a button");
        for step in 1..=buttons.len() {
            let to = go(&mut screen, Named::ArrowRight);
            assert_eq!(to, buttons[(from + step) % buttons.len()], "step {step}");
        }
        assert_eq!(go(&mut screen, Named::ArrowLeft), skip - 1);
        assert_eq!(go(&mut screen, Named::ArrowRight), skip);
        // Down: a row at a time, to Cancel in the last one; Up comes back to the first.
        let rename_to = at(&stops, "Rename to");
        let close = at(&stops, "Cancel");
        let second = go(&mut screen, Named::ArrowDown);
        assert!((skip + 2..skip + 5).contains(&second), "older to smaller");
        let third = go(&mut screen, Named::ArrowDown);
        assert!((skip + 5..skip + 8).contains(&third), "the renames");
        assert_eq!(go(&mut screen, Named::ArrowDown), rename_to);
        assert_eq!(go(&mut screen, Named::ArrowDown), close);
        stays(&mut screen, Named::ArrowDown);
        for _ in 0..4 {
            go(&mut screen, Named::ArrowUp);
        }
        assert!(screen.at() < Some(skip + 2), "the first row");
        stays(&mut screen, Named::ArrowUp);
        // Enter presses the answer the arrows chose.
        screen.focus(SAFE_ID);
        go(&mut screen, Named::ArrowRight);
        let (messages, _) = screen.press(Named::Enter);
        assert!(
            matches!(
                messages[..],
                [Message::FileOps(FileOpsMsg::Conflict {
                    choice: ConflictChoice::Skip,
                    for_all: true,
                    ..
                })]
            ),
            "{messages:?}"
        );
    }
    cancel(&mut harness, job).await;
}

/// Enter pressed blindly overwrites nothing: Skip has the ring in a window of its own, no answer
/// has it in the main window, and the first arrow there goes to Skip, not to Overwrite.
#[tokio::test]
async fn a_blind_enter_never_overwrites() {
    let (_root, mut harness) = two_trees().await;
    let job = conflict(&mut harness).await;
    {
        let mut screen = Screen::new(file_ops_layer(&harness)).await;
        rested(&mut screen);
        screen.focus(SAFE_ID);
        let (messages, _) = screen.press(Named::Enter);
        assert!(skips(&messages), "{messages:?}");
        for arrow in ARROWS {
            let mut screen = Screen::new(file_ops_layer(&harness)).await;
            rested(&mut screen);
            assert_eq!(screen.at(), None, "nothing has the ring");
            let (messages, _) = screen.press(Named::Enter);
            assert!(messages.is_empty(), "{messages:?}");
            go(&mut screen, arrow);
            let (messages, _) = screen.press(Named::Enter);
            assert!(skips(&messages), "{arrow:?}: {messages:?}");
        }
        // The new name is a text field: the arrows are its own.
        let mut screen = Screen::new(file_ops_layer(&harness)).await;
        rested(&mut screen);
        let field = screen
            .stops()
            .iter()
            .position(|seen| seen.kind.is_none())
            .expect("the new name");
        while screen.at() != Some(field) {
            screen.tab(false);
        }
        for arrow in ARROWS {
            let (messages, _) = screen.press(arrow);
            assert!(messages.is_empty(), "{messages:?}");
            assert_eq!(screen.at(), Some(field), "{arrow:?}");
        }
    }
    // And Enter that no control took, as the app gets it, answers nothing.
    harness.press("Enter").await;
    assert!(harness.app.file_ops.jobs.asking().is_some(), "still asking");
    cancel(&mut harness, job).await;
}

#[tokio::test]
async fn the_arrows_walk_the_question_about_a_failing_file() {
    let (root, mut harness) = two_trees().await;
    let job = conflict(&mut harness).await;
    let tracked = harness.app.file_ops.jobs.get_mut(job).expect("followed");
    tracked.snapshot.question = Some(Question::Error(Failure {
        path: VfsPath::local(root.path().join("left").join("diff.txt")),
        code: "not_found".to_owned(),
        message: String::new(),
        target: None,
        said: None,
        reason: None,
    }));
    {
        let mut screen = Screen::new(file_ops_layer(&harness)).await;
        rested(&mut screen);
        assert_eq!(go(&mut screen, Named::ArrowDown), 0, "Retry, the safe one");
        assert_eq!(go(&mut screen, Named::ArrowRight), 1, "Skip");
        stays(&mut screen, Named::ArrowDown);
        let (messages, _) = screen.press(Named::Enter);
        assert!(
            matches!(
                messages[..],
                [Message::FileOps(FileOpsMsg::Error {
                    choice: ErrorChoice::Skip,
                    all: false,
                    ..
                })]
            ),
            "{messages:?}"
        );
    }
    cancel(&mut harness, job).await;
}

/// F8's question opens without the ring: the first arrow goes to Cancel, the next to its
/// neighbours.
#[tokio::test]
async fn the_first_arrow_of_the_delete_question_goes_to_cancel() {
    let (_root, mut harness) = beside_a_file().await;
    harness.press("F8").await;
    let mut screen = Screen::new(file_ops_layer(&harness)).await;
    let stops = screen.stops();
    let (ok, queue, close) = (at(&stops, "OK"), at(&stops, "Queue"), at(&stops, "Cancel"));
    assert_eq!(go(&mut screen, Named::ArrowRight), close);
    assert_eq!(go(&mut screen, Named::ArrowLeft), queue);
    assert_eq!(go(&mut screen, Named::ArrowLeft), ok);
    assert_eq!(go(&mut screen, Named::ArrowLeft), close, "round the end");
}

/// F5's form: its buttons are one group; the target, the presets and the checkboxes keep their
/// arrows.
#[tokio::test]
async fn only_a_button_gives_its_arrows_away() {
    let (_root, mut harness) = beside_a_file().await;
    harness.press("F5").await;
    let mut screen = Screen::new(file_ops_layer(&harness)).await;
    let stops = screen.stops();
    let presets = first_of(&stops, Kind::Choice);
    let verify = first_of(&stops, Kind::Toggle);
    let ok = at(&stops, "OK");
    while screen.at() != Some(presets) {
        screen.tab(false);
    }
    let (messages, taken) = screen.press(Named::ArrowDown);
    assert!(taken);
    assert!(
        matches!(messages[..], [Message::FileOps(FileOpsMsg::Preset(_))]),
        "{messages:?}"
    );
    assert_eq!(screen.at(), Some(presets));
    while screen.at() != Some(verify) {
        screen.tab(false);
    }
    stays(&mut screen, Named::ArrowDown);
    while screen.at() != Some(ok) {
        screen.tab(false);
    }
    assert_eq!(go(&mut screen, Named::ArrowRight), at(&stops, "Queue"));
    stays(&mut screen, Named::ArrowUp);
}

/// An MCP call's question comes unasked: no arrow goes from Deny to Allow, also once its keys
/// work; Tab does.
#[tokio::test]
async fn no_arrow_reaches_allow_in_the_mcp_question() {
    let root = tempfile::tempdir().expect("temp dir");
    let engine = headless_engine(root.path()).await;
    engine.attach_window();
    let mut harness = Harness::new(engine);
    let engine = harness.app.engine().clone();
    let ask = McpAsk {
        tool: "terminal_open".to_owned(),
        class: CommandClass::Exec,
        arguments: Vec::new(),
        panel: None,
        cursor: false,
        session: None,
    };
    let _call = tokio::spawn(async move { engine.ask_mcp(ask, Duration::from_secs(30)).await });
    while harness.app.engine().mcp_questions().is_empty() {
        tokio::task::yield_now().await;
    }
    harness.settle().await;
    let layer =
        mcp_confirm::layer(&harness.app.mcp_questions, true, theme::tokens(false)).expect("shown");
    let mut screen = Screen::new(layer).await;
    let deny = at(&screen.stops(), "Deny");
    screen.tab(false);
    while screen.at() != Some(deny) {
        screen.tab(false);
    }
    for arrow in ARROWS {
        stays(&mut screen, arrow);
    }
    screen.tab(false);
    assert_ne!(screen.at(), Some(deny), "Tab reaches Allow");
}
