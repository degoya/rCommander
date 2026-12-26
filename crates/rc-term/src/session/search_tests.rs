//! The search over a session whose text the test writes itself, so every step is its own.

use std::{path::PathBuf, sync::Arc};

use alacritty_terminal::vte::ansi::Processor;

use super::{
    Mark, ROWS, SearchQuery, SearchStatus, TermSearch,
    found::{Found, Hit, MAX_HITS, Step},
    text::{MAX_QUERY, Needle, Place},
};
use crate::{SessionOptions, TermId, TermSession, TermSize, test_support};

/// A terminal of 5 rows and `cols` columns with `scrollback` lines above them.
fn terminal(cols: u16, scrollback: usize) -> TermSession {
    let (spawned, _fake, _program) = test_support::spawned();
    TermSession::start(
        TermId::next(),
        spawned,
        SessionOptions {
            title: "fake".into(),
            shell: "fake".into(),
            cwd: PathBuf::from("/start"),
            size: TermSize { rows: 5, cols },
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

fn query(text: &str) -> SearchQuery {
    SearchQuery {
        text: text.into(),
        case_sensitive: false,
    }
}

async fn found(session: &TermSession, text: &str) -> TermSearch {
    let search = session.search(&query(text), None).expect("a text");
    assert!(search.refresh().await);
    search
}

/// The count and the current match's number.
fn numbers(search: &TermSearch) -> (usize, Option<usize>) {
    let status = search.status();
    assert!(status.complete && !status.more);
    (status.count, status.current)
}

fn marks(session: &TermSession, search: &TermSearch) -> Vec<Mark> {
    search.marks(&session.shared.term.lock())
}

/// The text under each mark of the view, the current match in brackets.
fn marked(session: &TermSession, search: &TermSearch) -> Vec<String> {
    let term = session.shared.term.lock();
    let offset = i32::try_from(term.grid().display_offset()).expect("small");
    search
        .marks(&term)
        .into_iter()
        .map(|mark| {
            let row = &term.grid()
                [alacritty_terminal::index::Line(i32::try_from(mark.row).expect("small") - offset)];
            let text: String = (mark.first..=mark.last)
                .map(|column| row[alacritty_terminal::index::Column(column)].c)
                .collect();
            if mark.current {
                format!("[{text}]")
            } else {
                text
            }
        })
        .collect()
}

#[tokio::test]
async fn matches_on_the_screen_and_above_it_forward_and_back_round_the_ends() {
    let session = terminal(30, 100);
    show(&session, "needle one\r\n");
    for number in 0..20 {
        show(&session, &format!("line {number}\r\n"));
    }
    show(&session, "needle two\r\nlast needle");
    let search = found(&session, "needle").await;
    assert_eq!(numbers(&search), (3, Some(3)), "the last one in the view");
    assert_eq!(session.shared.term.lock().grid().display_offset(), 0);
    assert_eq!(marked(&session, &search), ["needle", "[needle]"]);
    search.go(true);
    assert_eq!(numbers(&search), (3, Some(2)));
    search.go(true);
    assert_eq!(numbers(&search), (3, Some(1)));
    assert_eq!(marked(&session, &search), ["[needle]"], "scrolled to it");
    search.go(true);
    assert_eq!(numbers(&search), (3, Some(3)), "round the top");
    assert_eq!(marked(&session, &search), ["needle", "[needle]"]);
    search.go(false);
    assert_eq!(numbers(&search), (3, Some(1)), "round the end");
}

#[tokio::test]
async fn capitals_count_only_when_asked() {
    let session = terminal(40, 10);
    show(&session, "Error error ERROR \u{c4}rger \u{e4}rger");
    assert_eq!(numbers(&found(&session, "eRRor").await).0, 3);
    assert_eq!(numbers(&found(&session, "\u{c4}RGER").await).0, 2);
    for (text, count) in [("error", 1), ("Error", 1), ("\u{e4}rger", 1), ("eRRor", 0)] {
        let query = SearchQuery {
            text: text.into(),
            case_sensitive: true,
        };
        let search = session.search(&query, None).expect("a text");
        search.refresh().await;
        assert_eq!(search.status().count, count, "{text}");
    }
}

/// The text is looked for as it is typed, no pattern.
#[tokio::test]
async fn the_text_is_no_pattern() {
    let session = terminal(30, 10);
    show(&session, "a.b axb [x] \\d+ 100%");
    for text in ["a.b", "[x]", "\\d+", "100%"] {
        assert_eq!(numbers(&found(&session, text).await).0, 1, "{text}");
    }
    assert!(session.search(&query(""), None).is_none());
    assert!(session.search(&query("\r\n"), None).is_none());
}

/// Two rows the terminal wrapped are one line, two lines are not.
#[tokio::test]
async fn a_match_goes_over_a_wrapped_line() {
    let session = terminal(10, 20);
    show(&session, "1234567needle\r\nnee\r\ndle");
    let search = found(&session, "needle").await;
    assert_eq!(numbers(&search), (1, Some(1)));
    assert_eq!(marked(&session, &search), ["[nee]", "[dle]"]);
    // Also where the history ends between the rows, and once both are in it.
    for _ in 0..8 {
        show(&session, "\r\nmore");
        search.refresh().await;
        assert_eq!(numbers(&search), (1, Some(1)));
    }
}

#[tokio::test]
async fn wide_characters_umlauts_and_emoji_are_found_and_marked_whole() {
    let session = terminal(20, 20);
    show(
        &session,
        "a\u{4e2d}\u{6587}b \u{1f600}! \r\nu\u{308}ber cafe\u{301}\r\n",
    );
    let wide = found(&session, "\u{6587}b").await;
    assert_eq!(numbers(&wide).0, 1);
    let mark = marks(&session, &wide)[0];
    assert_eq!((mark.row, mark.first, mark.last), (0, 3, 5));
    let emoji = found(&session, "\u{1f600}").await;
    let mark = marks(&session, &emoji)[0];
    assert_eq!((mark.first, mark.last), (7, 8));
    // Typed composed or with a combining mark, and written either way.
    for text in ["\u{fc}ber", "u\u{308}ber", "\u{dc}BER", "caf\u{e9}"] {
        assert_eq!(numbers(&found(&session, text).await).0, 1, "{text}");
    }
    assert_eq!(numbers(&found(&session, "uber").await).0, 0);
}

/// A wide character that no longer fits goes to the next row and leaves a gap that is no text.
#[tokio::test]
async fn a_wide_character_wrapped_early_leaves_no_gap() {
    let session = terminal(6, 20);
    show(&session, "abcde\u{4e2d}x");
    let search = found(&session, "e\u{4e2d}x").await;
    assert_eq!(numbers(&search).0, 1);
    let places: Vec<_> = marks(&session, &search)
        .iter()
        .map(|mark| (mark.row, mark.first, mark.last))
        .collect();
    assert_eq!(places, [(0, 4, 4), (1, 0, 2)]);
}

/// New output: the current match stays on its text, the count grows, old lines fall out.
#[tokio::test]
async fn matches_stay_on_their_text_while_output_comes() {
    let session = terminal(30, 20);
    show(&session, "hit a\r\nhit b\r\nhit c\r\n");
    let search = found(&session, "hit").await;
    search.go(true);
    assert_eq!(numbers(&search), (3, Some(2)));
    show(&session, "x\r\nhit d\r\nx\r\nx\r\n");
    search.refresh().await;
    assert_eq!(numbers(&search), (4, Some(2)));
    // "hit a" is the first to fall out of the 20 lines above the screen.
    while session.screen(20).scrollback.first().map(String::as_str) != Some("hit b") {
        show(&session, "x\r\n");
    }
    search.refresh().await;
    assert_eq!(numbers(&search), (3, Some(1)));
    assert_eq!(session.shared.term.lock().grid().display_offset(), 0);
    show(&session, "x\r\n");
    search.refresh().await;
    assert_eq!(
        numbers(&search),
        (2, Some(1)),
        "the next one takes its place"
    );
    for _ in 0..30 {
        show(&session, "x\r\n");
    }
    search.refresh().await;
    assert_eq!(numbers(&search), (0, None));
    show(&session, "hit e\r\n");
    search.refresh().await;
    assert_eq!(numbers(&search), (1, Some(1)));
}

/// What a frame marks between two readings is on the text it was found in, or not marked.
#[tokio::test]
async fn a_frame_before_the_next_reading_marks_no_other_text() {
    let session = terminal(30, 20);
    show(&session, "one hit\r\n");
    let search = found(&session, "hit").await;
    show(&session, "x\r\ny\r\n");
    assert_eq!(marked(&session, &search), ["[hit]"]);
    show(&session, "\x1b[H\x1b[Kother");
    assert!(marked(&session, &search).is_empty());
    search.refresh().await;
    assert_eq!(numbers(&search), (0, None));
}

#[tokio::test]
async fn another_width_breaks_the_lines_anew_and_keeps_the_current_match() {
    let session = terminal(30, 100);
    for number in 0..12 {
        show(&session, &format!("some words, then hit {number}\r\n"));
    }
    let search = found(&session, "hit").await;
    search.go(true);
    search.go(true);
    assert_eq!(numbers(&search), (12, Some(10)));
    session.shared.resize(TermSize { rows: 5, cols: 9 });
    search.refresh().await;
    assert_eq!(numbers(&search), (12, Some(10)));
    session.shared.resize(TermSize { rows: 9, cols: 40 });
    search.refresh().await;
    assert_eq!(numbers(&search), (12, Some(10)));
}

/// A full-screen program has a screen of its own: that is searched while it runs.
#[tokio::test]
async fn a_full_screen_program_is_searched_while_it_is_shown() {
    let session = terminal(30, 100);
    show(&session, "hit\r\nhit\r\n");
    let search = found(&session, "hit").await;
    show(&session, "\x1b[?1049h\x1b[Hhit in the editor");
    assert!(marks(&session, &search).is_empty(), "not read yet");
    search.refresh().await;
    assert_eq!(numbers(&search), (1, Some(1)));
    assert_eq!(marked(&session, &search), ["[hit]"]);
    show(&session, "\x1b[?1049l");
    search.refresh().await;
    assert_eq!(numbers(&search).0, 2);
}

#[tokio::test]
async fn a_cleared_history_takes_its_matches_with_it() {
    let session = terminal(30, 100);
    show(&session, "hit\r\n\r\n\r\n\r\n\r\n\r\nhit");
    let search = found(&session, "hit").await;
    assert_eq!(numbers(&search).0, 2);
    show(&session, "\x1b[3J");
    search.refresh().await;
    assert_eq!(numbers(&search), (1, Some(1)));
}

/// A long history is read in steps that let the lock go, and a step is short.
#[tokio::test]
async fn a_long_history_is_read_in_bounded_steps() {
    let rows = usize::try_from(ROWS).expect("small");
    let session = terminal(30, rows * 4);
    for _ in 0..rows * 5 {
        show(&session, "hit\r\n");
    }
    let search = session.search(&query("hit"), None).expect("a text");
    let mut scan = search.scan.lock().await;
    let mut steps = 1;
    while !search.step(&mut scan) {
        assert!(!search.status().complete);
        assert!(session.shared.term.try_lock_unfair().is_some());
        steps += 1;
    }
    drop(scan);
    assert_eq!(steps, 4);
    assert_eq!(numbers(&search).0, rows * 4 + 4);
    // Later output costs one step.
    show(&session, "hit\r\n");
    assert!(search.step(&mut *search.scan.lock().await));
    assert_eq!(numbers(&search).0, rows * 4 + 4);
}

#[tokio::test]
async fn a_newer_text_ends_the_search_and_begins_at_its_match() {
    let session = terminal(30, 1000);
    for number in 0..600 {
        show(&session, &format!("hit {number}\r\n"));
    }
    let old = found(&session, "hi").await;
    old.go(true);
    old.go(true);
    assert_eq!(old.status().current, Some(598));
    let new = session.search(&query("hit"), Some(&old)).expect("a text");
    old.cancel();
    drop(old);
    new.refresh().await;
    assert_eq!(numbers(&new), (600, Some(598)));
    let ended = session.search(&query("hit"), None).expect("a text");
    ended.cancel();
    assert!(ended.refresh().await, "there is nothing left to do");
    assert_eq!(ended.status(), SearchStatus::default());
}

/// The session counts its lines only while a search lives.
#[tokio::test]
async fn a_dropped_search_leaves_nothing_behind() {
    let session = terminal(30, 100);
    let search = found(&session, "x").await;
    let pushed = || super::lock(&session.shared.lines).pushed();
    show(&session, "\r\n\r\n\r\n\r\n\r\n\r\n");
    assert_eq!(pushed(), 2);
    drop(search);
    show(&session, "\r\n\r\n\r\n");
    assert_eq!(pushed(), 2);
}

/// Past the limit the oldest matches go and the count says there are more, until those lines
/// have left the history.
#[test]
fn past_the_limit_the_number_is_said_to_be_more() {
    let place = |line| Place { line, column: 0 };
    let hit = |line| Hit {
        start: place(line),
        end: place(line),
    };
    let last = i64::try_from(MAX_HITS).expect("small") + 5;
    let mut found = Found::new(1, place(last));
    let step = |oldest, settled| Step {
        epoch: 1,
        oldest,
        next: last,
        settled,
        live: Some(Vec::new()),
    };
    assert!(found.take(step(0, (0..last).map(hit).collect())));
    assert_eq!((found.len(), found.more()), (MAX_HITS, true));
    assert_eq!(found.index(), Some(MAX_HITS - 1));
    found.take(step(4, Vec::new()));
    assert!(found.more());
    found.take(step(5, Vec::new()));
    assert_eq!((found.len(), found.more()), (MAX_HITS, false));
}

/// People look for tokens and passwords, too: no `Debug` output has the text.
#[tokio::test]
async fn the_text_is_in_no_debug_output() {
    let session = terminal(30, 100);
    show(&session, "s3cret output");
    let query = query("s3cret");
    let search = Arc::new(session.search(&query, None).expect("a text"));
    search.refresh().await;
    for shown in [
        format!("{query:?}"),
        format!("{search:?}"),
        format!("{:?}", search.status()),
        format!("{:?}", marks(&session, &search)),
        format!("{session:?}"),
    ] {
        assert!(!shown.contains("cret"), "{shown}");
        assert!(!shown.contains("output"), "{shown}");
    }
}

#[test]
fn a_long_text_is_cut() {
    let needle = Needle::new(&query(&"x".repeat(MAX_QUERY * 2))).expect("a text");
    assert_eq!(needle.len(), MAX_QUERY);
}
