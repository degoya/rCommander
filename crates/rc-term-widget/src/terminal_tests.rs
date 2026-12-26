use alacritty_terminal::{event::Event as TermUiEvent, term::ClipboardType};
use iced::keyboard::{
    Key, Modifiers,
    key::{Code, Named, NativeCode, Physical},
};
use std::{path::PathBuf, sync::Arc};

use rc_term::{
    SearchQuery, SessionOptions, Spawned, TermBackend, TermError, TermEvent, TermId, TermSession,
    TermSize,
};

use super::{Event, ReservedKey, Settings, Terminal, burst};
use crate::input::{KeyInput, key_input};

/// A program that takes everything and says nothing.
struct Silent;

impl TermBackend for Silent {
    fn write(&self, _bytes: Vec<u8>) -> Result<(), TermError> {
        Ok(())
    }

    fn resize(&self, _size: TermSize) -> Result<(), TermError> {
        Ok(())
    }

    fn shutdown(&self) {}
}

fn terminal(settings: &Settings) -> Terminal {
    let (_program, events) = tokio::sync::mpsc::channel(1);
    let spawned = Spawned {
        backend: Box::new(Silent),
        events,
    };
    let options = SessionOptions {
        title: "fake".into(),
        shell: "fake".into(),
        cwd: PathBuf::from("/start"),
        size: TermSize { rows: 4, cols: 20 },
        scrollback: 100,
    };
    let session = TermSession::start(TermId::next(), spawned, options);
    Terminal::new(Arc::new(session), settings)
}

/// The search's chord takes no other key from the program (RC-130-88): what was sent before is
/// sent now, Ctrl+F and Ctrl+G among it.
#[tokio::test]
async fn the_search_s_chord_is_the_only_key_the_program_loses() {
    let anywhere = Physical::Unidentified(NativeCode::Unidentified);
    let both = Modifiers::CTRL | Modifiers::SHIFT;
    let mut terminal = terminal(&Settings::default());
    let find = ReservedKey {
        character: "g".to_owned(),
        modifiers: both,
    };
    let g = Key::Character("G".into());
    assert!(!terminal.is_reserved(&g, anywhere, both), "switched off");
    terminal.set_reserved(vec![find], true);
    assert!(terminal.is_reserved(&g, anywhere, both));
    let mode = *terminal.session().term().lock().mode();
    for letter in 'a'..='z' {
        for modifiers in [Modifiers::empty(), Modifiers::CTRL, Modifiers::ALT] {
            let key = Key::Character(letter.to_string().into());
            assert!(!terminal.is_reserved(&key, anywhere, modifiers), "{letter}");
            let text = letter.to_string();
            let sent = key_input(&terminal.bindings, &key, modifiers, Some(&text), mode);
            assert!(matches!(sent, KeyInput::Write(_)), "{letter} {modifiers:?}");
        }
    }
    for named in [Named::Enter, Named::Escape, Named::Tab, Named::F3] {
        for modifiers in [Modifiers::empty(), Modifiers::SHIFT] {
            assert!(!terminal.is_reserved(&Key::Named(named), anywhere, modifiers));
        }
    }
}

/// The matches of the search the app sets are marked, and none after it is taken away.
#[tokio::test]
async fn a_search_is_marked_while_it_is_set() {
    let mut terminal = terminal(&Settings::default());
    terminal.session().show_local("one two one");
    let query = SearchQuery {
        text: "one".into(),
        case_sensitive: false,
    };
    let search = terminal.session().search(&query, None).expect("a text");
    assert!(search.refresh().await);
    terminal.set_search(Some(Arc::new(search)));
    let count = |terminal: &Terminal| {
        let shared = terminal.session().term();
        let term = shared.lock();
        terminal.marks(&term).len()
    };
    assert_eq!(count(&terminal), 2);
    terminal.set_search(None);
    assert_eq!(count(&terminal), 0);
}

#[test]
fn a_program_copy_to_the_clipboard_reaches_the_app_and_the_end_ends() {
    let id = TermId(7);
    let mut events = Vec::new();
    let copy = TermUiEvent::ClipboardStore(ClipboardType::Clipboard, "picked".into());
    assert!(!burst(id, TermEvent::Ui(copy), &mut events));
    let selection = TermUiEvent::ClipboardStore(ClipboardType::Selection, "primary".into());
    assert!(!burst(id, TermEvent::Ui(selection), &mut events));
    assert!(!burst(id, TermEvent::Wakeup, &mut events));
    assert!(
        matches!(&events[..], [Event::Copy(copied, text)] if *copied == id && text == "picked")
    );
    assert!(burst(id, TermEvent::Exited(Some(0)), &mut events));
}

/// A character key on a German layout: the key gives an O umlaut, upper case with Shift.
#[test]
fn a_reserved_key_matches_its_character_and_modifiers_only() {
    let anywhere = Physical::Unidentified(NativeCode::Unidentified);
    let toggle = ReservedKey {
        character: "\u{f6}".to_owned(),
        modifiers: Modifiers::CTRL,
    };
    let o_umlaut = Key::Character("\u{f6}".into());
    assert!(toggle.matches(&o_umlaut, anywhere, Modifiers::CTRL));
    let upper = Key::Character("\u{d6}".into());
    assert!(toggle.matches(&upper, anywhere, Modifiers::CTRL));
    assert!(!toggle.matches(&o_umlaut, anywhere, Modifiers::CTRL | Modifiers::SHIFT));
    assert!(!toggle.matches(&o_umlaut, anywhere, Modifiers::empty()));
    let circumflex = Key::Character("^".into());
    assert!(!toggle.matches(&circumflex, anywhere, Modifiers::CTRL));
    assert!(!toggle.matches(&Key::Named(Named::Tab), anywhere, Modifiers::CTRL));
}

/// A key named by place (RC-100-48) matches wherever it sits, whatever it prints - a dead key,
/// which gives no character, too.
#[test]
fn a_reserved_key_by_place_matches_its_place_on_every_layout() {
    let toggle = ReservedKey {
        character: "[Semicolon]".to_owned(),
        modifiers: Modifiers::CTRL,
    };
    let semicolon = Physical::Code(Code::Semicolon);
    for character in ["\u{f6}", ";", "\u{f1}"] {
        let key = Key::Character(character.into());
        assert!(
            toggle.matches(&key, semicolon, Modifiers::CTRL),
            "{character}"
        );
        assert!(!toggle.matches(&key, semicolon, Modifiers::empty()));
    }
    let o_umlaut = Key::Character("\u{f6}".into());
    assert!(!toggle.matches(&o_umlaut, Physical::Code(Code::Quote), Modifiers::CTRL));
    let acute = ReservedKey {
        character: "[Quote]".to_owned(),
        modifiers: Modifiers::CTRL,
    };
    let quote = Physical::Code(Code::Quote);
    assert!(acute.matches(&Key::Unidentified, quote, Modifiers::CTRL));
}

#[test]
fn a_program_copy_past_the_limit_never_reaches_the_app() {
    let id = TermId(7);
    let mut events = Vec::new();
    let fits = "a".repeat(rc_term::osc::MAX_CLIPBOARD);
    let copy = TermUiEvent::ClipboardStore(ClipboardType::Clipboard, fits);
    assert!(!burst(id, TermEvent::Ui(copy), &mut events));
    let long = "a".repeat(rc_term::osc::MAX_CLIPBOARD + 1);
    let copy = TermUiEvent::ClipboardStore(ClipboardType::Clipboard, long);
    assert!(!burst(id, TermEvent::Ui(copy), &mut events));
    assert!(
        matches!(&events[..], [Event::Copy(_, text)] if text.len() == rc_term::osc::MAX_CLIPBOARD)
    );
}
