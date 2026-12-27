//! The search bar through `apply`, without a window: what opens and closes it, its keys, the
//! switch, and that nobody but the person reads the text. A test does the readings itself, which
//! the window runs as tasks. Tests that need a terminal run on Unix (`sh`).

use rc_db::Db;
use rc_engine::{Command, EngineEvent, settings::TERMINAL_SEARCH_KEY};
use rc_term::SearchStatus;
use serde_json::json;

use super::{FindMsg, Typed, concerns, load, view::state, wrap};
use crate::{
    app::{
        Effect, Message,
        harness::{Harness, headless_engine},
    },
    i18n::t,
};

const CHORD: &str = "Ctrl+Shift+G";

/// People look for tokens and passwords: a message that is logged with `{:?}` shows none.
#[test]
fn the_text_looked_for_is_in_no_debug_output() {
    let message = wrap(FindMsg::Input(Typed("hunter2".to_owned())));
    let shown = format!("{message:?} {message:#?}");
    assert!(!shown.contains("hunter2"), "{shown}");
    assert!(shown.contains("Typed(..)"), "{shown}");
}

#[tokio::test]
async fn the_switch_is_on_until_it_is_turned_off() {
    let root = tempfile::tempdir().expect("temp dir");
    let engine = headless_engine(root.path()).await;
    let db = Db::open_in_memory().await.expect("db");
    assert!(engine.attach_db(db.clone()));
    assert!(load(db.clone()).await);
    engine
        .dispatch(Command::SetSetting {
            key: TERMINAL_SEARCH_KEY.into(),
            value: json!(false),
        })
        .await
        .expect("stored");
    assert!(!load(db).await);
    assert!(concerns(TERMINAL_SEARCH_KEY));
    assert!(!concerns("terminal.follow_panel"));
}

#[tokio::test]
async fn a_change_of_the_switch_is_read() {
    let (_root, mut harness) = Harness::temp().await;
    assert!(harness.app.find_is_on(), "before the setting was read");
    let changed = Message::Engine(EngineEvent::SettingChanged {
        key: TERMINAL_SEARCH_KEY.into(),
    });
    assert!(matches!(harness.app.apply(changed)[..], [Effect::Task(_)]));
    harness.send(wrap(FindMsg::On(false))).await;
    assert!(!harness.app.find_is_on());
    harness.send(wrap(FindMsg::On(true))).await;
    assert!(harness.app.find_is_on());
}

/// The file list has no use for the chord, and the command from elsewhere opens nothing there.
#[tokio::test]
async fn without_a_terminal_there_is_no_bar() {
    let (_root, mut harness) = Harness::temp().await;
    harness.press(CHORD).await;
    assert!(harness.app.find_terminal().is_none());
    assert!(harness.app.info.is_none());
}

#[test]
fn the_count_says_when_there_are_more() {
    let status = SearchStatus {
        count: 10_000,
        more: true,
        current: Some(9_998),
        row: None,
        complete: true,
    };
    assert_eq!(state(&status), "9998 of 10000+");
    let all = SearchStatus {
        count: 3,
        more: false,
        current: Some(2),
        ..status
    };
    assert_eq!(state(&all), "2 of 3");
    let none = SearchStatus {
        complete: true,
        ..SearchStatus::default()
    };
    assert_eq!(state(&none), t!("terminal.find.none"));
    assert_eq!(
        state(&SearchStatus::default()),
        t!("terminal.find.searching"),
        "nothing found yet is not nothing found"
    );
}

#[cfg(unix)]
mod with_a_shell {
    use std::sync::Arc;

    use iced::{Size, advanced::Layout};
    use rc_engine::{PanelId, TermId};

    use super::*;
    use crate::{
        app::{
            field_walk::probe::Screen,
            harness::{chord, laid_out},
            keys::PromptKind,
            terminal_pane::TermMessage,
        },
        term, theme,
    };

    /// A harness whose left panel shows a shell, with the widget the window would have made.
    async fn with_sh() -> (tempfile::TempDir, Harness, TermId) {
        let (root, mut harness) = Harness::temp().await;
        let terminal = open_sh(&mut harness).await;
        (root, harness, terminal)
    }

    async fn open_sh(harness: &mut Harness) -> TermId {
        let sh = term::shells()
            .iter()
            .position(|profile| profile.id == "sh")
            .expect("sh on a Unix PATH");
        let choose = TermMessage::Choose(PanelId::Left);
        harness.send(Message::Terminal(choose)).await;
        let pick = TermMessage::Pick(sh);
        harness.send(Message::Terminal(pick)).await;
        // The task only gives it the keyboard.
        drop(harness.app.show_terminal(PanelId::Left));
        harness
            .app
            .shown_terminal(PanelId::Left)
            .expect("the panel shows it")
    }

    fn print(harness: &Harness, terminal: TermId, text: &str) {
        harness
            .app
            .engine()
            .terminal_session(terminal)
            .expect("its session")
            .show_local(text);
    }

    /// What the task of `find_read` does.
    async fn read(harness: &mut Harness) {
        loop {
            let bar = harness.app.terms.find.bar.as_ref().expect("a bar");
            let search = Arc::clone(bar.search.as_ref().expect("a text to look for"));
            let number = bar.number;
            let all = search.refresh().await;
            let ended = FindMsg::Read {
                search: number,
                all,
            };
            harness.send(wrap(ended)).await;
            if all {
                return;
            }
        }
    }

    async fn look_for(harness: &mut Harness, text: &str) {
        let typed = Typed(text.to_owned());
        harness.send(wrap(FindMsg::Input(typed))).await;
        if !text.is_empty() {
            read(harness).await;
        }
    }

    fn status(harness: &Harness) -> SearchStatus {
        harness.app.terms.find.bar.as_ref().expect("a bar").status
    }

    #[tokio::test]
    async fn enter_and_shift_enter_walk_the_matches_round_the_ends() {
        let (_root, mut harness, terminal) = with_sh().await;
        print(&harness, terminal, "a needle\r\nNeedle two\r\n");
        harness.press(CHORD).await;
        assert_eq!(harness.app.find_terminal(), Some(terminal));
        look_for(&mut harness, "needle").await;
        assert_eq!(status(&harness).count, 2);
        let first = status(&harness).current.expect("a current match");
        harness.press("Enter").await;
        let other = status(&harness).current.expect("a current match");
        assert_ne!(first, other);
        harness.press("Shift+Enter").await;
        assert_eq!(status(&harness).current, Some(first));
        harness.press("Enter").await;
        harness.press("Enter").await;
        assert_eq!(status(&harness).current, Some(first), "round the end");

        harness.send(wrap(FindMsg::Case(true))).await;
        read(&mut harness).await;
        assert_eq!(status(&harness).count, 1);
        look_for(&mut harness, "").await;
        assert_eq!(status(&harness), SearchStatus::default());
    }

    /// The window reads again after output; a reading of the text before changes nothing.
    #[tokio::test]
    async fn new_output_is_searched_and_an_older_search_is_ignored() {
        let (_root, mut harness, terminal) = with_sh().await;
        print(&harness, terminal, "needle\r\n");
        harness.press(CHORD).await;
        look_for(&mut harness, "needle").await;
        assert_eq!(status(&harness).count, 1);
        print(&harness, terminal, "needle again\r\n");
        let redraw = rc_term_widget::Event::Redraw(terminal);
        let effects = harness
            .app
            .apply(Message::Terminal(TermMessage::Widget(redraw)));
        assert!(matches!(effects[..], [Effect::Task(_)]));
        read(&mut harness).await;
        assert_eq!(status(&harness).count, 2);

        let typed = FindMsg::Input(Typed("nowhere".to_owned()));
        harness.send(wrap(typed)).await;
        let older = FindMsg::Read {
            search: 1,
            all: true,
        };
        harness.send(wrap(older)).await;
        assert!(!status(&harness).complete, "the older search's end");
        read(&mut harness).await;
        assert_eq!(status(&harness).count, 0);
        assert!(status(&harness).complete);
    }

    #[tokio::test]
    async fn escape_closes_the_bar_and_the_terminal_has_the_keyboard() {
        let (_root, mut harness, terminal) = with_sh().await;
        harness.press(CHORD).await;
        let effects = harness.app.apply(Message::Key(chord("Escape")));
        assert!(matches!(
            effects[..],
            [Effect::FocusTerminal(PanelId::Left)]
        ));
        assert!(harness.app.find_terminal().is_none());

        // Used by a widget: the terminal's was its program's, the field's closes the bar.
        harness.press(CHORD).await;
        let asks = harness.app.apply(Message::KeyCaptured(chord("Escape")));
        assert!(matches!(asks[..], [Effect::Task(_)]));
        let programs = FindMsg::Escape { in_terminal: true };
        harness.send(wrap(programs)).await;
        assert_eq!(harness.app.find_terminal(), Some(terminal));
        let fields = FindMsg::Escape { in_terminal: false };
        harness.send(wrap(fields)).await;
        assert!(harness.app.find_terminal().is_none());
    }

    /// Closed, the bar takes nothing: each key goes where it went before. Open, it takes no key
    /// the terminal used but looks at Escape.
    #[tokio::test]
    async fn the_keys_are_the_terminals_while_the_bar_is_closed() {
        let (_root, mut harness, _) = with_sh().await;
        let keys = [
            "Enter",
            "Shift+Enter",
            "Tab",
            "Escape",
            "Ctrl+F",
            "Ctrl+G",
            "Alt+C",
        ];
        for keys in keys {
            for message in [Message::Key(chord(keys)), Message::KeyCaptured(chord(keys))] {
                assert!(harness.app.find_intercept(&message).is_none(), "{keys}");
            }
        }
        assert!(harness.app.find_intercept(&Message::Press).is_none());
        harness.press(CHORD).await;
        for keys in ["Enter", "Shift+Enter", "Tab", "Ctrl+F", "Alt+C"] {
            let used = Message::KeyCaptured(chord(keys));
            assert!(harness.app.find_intercept(&used).is_none(), "{keys}");
        }
        harness.press("Tab").await;
        harness.press("Shift+Tab").await;
        assert_eq!(harness.fields_walked, [false, true]);
        assert_eq!(harness.app.active, PanelId::Left);
    }

    /// Off, the chord is the program's: the window does not act on it a second time.
    #[tokio::test]
    async fn switched_off_the_chord_is_the_programs() {
        let (_root, mut harness, _) = with_sh().await;
        harness.press(CHORD).await;
        harness.send(wrap(FindMsg::On(false))).await;
        assert!(harness.app.find_terminal().is_none(), "the bar closes");
        let used = harness.app.apply(Message::KeyCaptured(chord(CHORD)));
        assert!(used.is_empty());
        // From the menu: the status line says where the switch is.
        harness.press(CHORD).await;
        assert!(harness.app.find_terminal().is_none());
        assert_eq!(harness.app.info.as_deref(), Some(t!("terminal.find.off")));
    }

    #[tokio::test]
    async fn the_bar_goes_with_its_terminal() {
        let (_root, mut harness, first) = with_sh().await;
        harness.press(CHORD).await;
        harness.press("Ctrl+[Semicolon]").await;
        assert!(harness.app.find_terminal().is_none(), "the files are shown");
        harness.press("Ctrl+[Semicolon]").await;
        assert!(harness.app.find_terminal().is_none());

        harness.press(CHORD).await;
        assert_eq!(harness.app.find_terminal(), Some(first));
        let second = open_sh(&mut harness).await;
        assert_ne!(first, second);
        assert!(harness.app.find_terminal().is_none(), "another terminal");

        harness.press(CHORD).await;
        assert_eq!(harness.app.find_terminal(), Some(second));
        let close = TermMessage::Close(PanelId::Left, second);
        harness.send(Message::Terminal(close)).await;
        assert!(harness.app.find_terminal().is_none(), "a closed terminal");
    }

    /// Tab reaches the field, the X, the checkbox and, with a match, the two arrows; none has an
    /// access key, which would take Alt with a letter from the program.
    #[tokio::test]
    async fn every_control_is_a_stop_without_an_access_key() {
        let (_root, mut harness, terminal) = with_sh().await;
        print(&harness, terminal, "needle\r\n");
        harness.press(CHORD).await;
        for (text, stops) in [("", 3), ("needle", 5), ("nowhere", 3)] {
            look_for(&mut harness, text).await;
            let bar = harness.app.find_bar(terminal, theme::tokens(false));
            let mut screen = Screen::new(bar.expect("a bar")).await;
            let seen = screen.stops();
            assert_eq!(seen.len(), stops, "{text}: {seen:?}");
            assert!(seen.iter().all(|stop| stop.letter.is_none()), "{seen:?}");
            assert!(seen[0].kind.is_none(), "the field first: {seen:?}");
        }
        // The mask prompt in the other panel has the keys: Tab walks its card, not this one.
        drop(harness.app.open_prompt(PanelId::Right, PromptKind::Select));
        let bar = harness.app.find_bar(terminal, theme::tokens(false));
        let mut screen = Screen::new(bar.expect("a bar")).await;
        assert!(screen.stops().is_empty());
    }

    /// The card stays inside a narrow terminal, and lies at the bottom while the current match is
    /// where it would cover it.
    #[tokio::test]
    async fn the_card_stays_inside_and_off_the_current_match() {
        let (_root, mut harness, terminal) = with_sh().await;
        harness.press(CHORD).await;
        let size = Size::new(300.0, 400.0);
        for (row, bottom) in [(None, false), (Some(1), true), (Some(20), false)] {
            let bar = harness.app.terms.find.bar.as_mut().expect("a bar");
            bar.status.row = row;
            let bar = harness.app.find_bar(terminal, theme::tokens(false));
            let node = laid_out(bar.expect("a bar"), size).await;
            let card = Layout::new(&node)
                .children()
                .next()
                .expect("the card")
                .bounds();
            assert!(
                card.x >= 0.0 && card.x + card.width <= size.width,
                "{card:?}"
            );
            assert!(card.height < size.height / 2.0, "{card:?}");
            assert_eq!(card.y > size.height / 2.0, bottom, "{row:?}: {card:?}");
        }
    }
}
