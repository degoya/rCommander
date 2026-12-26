use std::path::PathBuf;

use alacritty_terminal::{
    grid::{Dimensions as _, Scroll},
    vte::ansi::Processor,
};

use super::super::{SessionOptions, TermId, TermSession, lock};
use crate::{TermSize, test_support};

/// A terminal of 4 rows and 20 columns with `scrollback` lines above them.
fn terminal(scrollback: usize) -> TermSession {
    let (spawned, _fake, _program) = test_support::spawned();
    TermSession::start(
        TermId::next(),
        spawned,
        SessionOptions {
            title: "fake".into(),
            shell: "fake".into(),
            cwd: PathBuf::from("/start"),
            size: TermSize { rows: 4, cols: 20 },
            scrollback,
        },
    )
}

fn show(session: &TermSession, text: &str) {
    let mut parser: Processor = Processor::new();
    session
        .shared
        .feed(|term| parser.advance(term, text.as_bytes()));
}

/// `count` lines `n0`, `n1`, ... from `first` on.
fn lines(first: usize, count: usize) -> String {
    (first..first + count)
        .map(|number| format!("n{number}\r\n"))
        .collect()
}

fn counted(session: &TermSession) -> (i64, u64) {
    let lines = lock(&session.shared.lines);
    (lines.pushed(), lines.epoch())
}

fn view(session: &TermSession) -> (usize, usize) {
    let term = session.shared.term.lock();
    (term.grid().display_offset(), term.grid().history_size())
}

fn scroll_back(session: &TermSession, by: i32) {
    session.shared.term.lock().scroll_display(Scroll::Delta(by));
}

#[tokio::test]
async fn nothing_is_counted_without_a_search() {
    let session = terminal(10);
    show(&session, &lines(0, 20));
    assert_eq!(counted(&session), (0, 0));
}

/// The count goes on when the history is full and its length stands still.
#[tokio::test]
async fn lines_are_counted_past_a_full_history() {
    let session = terminal(10);
    lock(&session.shared.lines).enter();
    let (_, epoch) = counted(&session);
    // The cursor's empty line is the last of the four.
    show(&session, &lines(0, 5));
    assert_eq!(counted(&session), (2, epoch));
    for step in 0..6 {
        show(&session, &lines(5 + step * 4, 4));
    }
    assert_eq!(counted(&session), (26, epoch));
    assert_eq!(view(&session), (0, 10), "the view stays at the bottom");
}

/// The view is where it is without a search: a view scrolled back keeps its text.
#[tokio::test]
async fn the_view_moves_as_it_does_without_a_search() {
    let (plain, counting) = (terminal(30), terminal(30));
    lock(&counting.shared.lines).enter();
    for session in [&plain, &counting] {
        show(session, &lines(0, 12));
        scroll_back(session, 5);
        show(session, &lines(12, 3));
    }
    assert_eq!(view(&plain), (8, 12));
    assert_eq!(view(&counting), view(&plain));
    for session in [&plain, &counting] {
        show(session, &lines(15, 25));
        show(session, "\x1b[3J");
    }
    assert_eq!(view(&counting), view(&plain));
    assert_eq!(view(&plain), (0, 0));
}

/// A full-screen program comes and goes: the view of the shell's screen is as it was, also when
/// the search ended meanwhile.
#[tokio::test]
async fn the_view_comes_back_from_a_full_screen_program() {
    for back in [0, 5] {
        for ends in [false, true] {
            let session = terminal(30);
            show(&session, &lines(0, 12));
            scroll_back(&session, back);
            let before = view(&session);
            lock(&session.shared.lines).enter();
            let (_, epoch) = counted(&session);
            show(&session, "\x1b[?1049h");
            show(&session, "editor");
            assert_ne!(counted(&session).1, epoch, "another text");
            if ends {
                lock(&session.shared.lines).leave();
            }
            show(&session, "\x1b[?1049l");
            assert_eq!(view(&session), before, "{back} {ends}");
            assert_eq!(
                lock(&session.shared.lines).counting(),
                !ends,
                "nothing is counted for nobody"
            );
        }
    }
}

#[tokio::test]
async fn a_size_a_cleared_history_and_a_flood_break_the_numbers() {
    let session = terminal(10);
    lock(&session.shared.lines).enter();
    show(&session, &lines(0, 8));
    let mut before = counted(&session).1;
    let mut raised = |what: &str| {
        let now = counted(&session).1;
        assert!(now > before, "{what}");
        before = now;
    };
    session.shared.resize(TermSize { rows: 4, cols: 9 });
    raised("size");
    show(&session, "\x1b[3J");
    raised("cleared");
    show(&session, &lines(8, 8));
    show(&session, &lines(16, 40));
    raised("more than the history holds");
}
