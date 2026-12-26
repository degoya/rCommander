//! The search in a terminal's output (RC-130-88): a small bar over the terminal, opened by
//! `terminal.find` (Ctrl+Shift+G, Cmd+F on a Mac, the menu). `rc_term` finds the matches and the
//! widget marks them; here is what the window does about it.
//!
//! One bar for the window, in the panel that shows the terminal. It lies over the terminal, so
//! the program's screen keeps its size. It closes with its terminal, and when its panel shows
//! something else. While it is open and the terminal does not have the keyboard, Enter goes to
//! the next match, Shift+Enter to the one before, Tab through the bar's stops, and Escape closes
//! it; every key the terminal takes stays the program's. While it is closed only the chord that
//! opens it is not the program's, and with `terminal.search` off not even that.
//!
//! The text looked for is kept only while the bar is open. It is in no log line, setting,
//! history or MCP answer, and the messages that carry it leave it out of their `Debug` ([`Typed`]).

mod view;

use std::{fmt, sync::Arc};

use iced::{Task, widget::operation};
use rc_db::Db;
use rc_engine::{
    Chord, PanelId, TermId,
    settings::{TERMINAL_SEARCH_KEY, stored_bool},
};
use rc_term::{MAX_QUERY, SearchQuery, SearchStatus, TermSearch};

use super::{App, Effect, Message, TermMessage};
use crate::{
    app::{escape::escape, field_walk},
    i18n::t,
    term,
};

/// The id of the bar's text field.
pub(in crate::app) const FIELD_ID: &str = "rcommander.terminal.find";

/// The view's top rows the bar lies over: with the current match in one of them it moves to the
/// bottom.
const COVERED_ROWS: usize = 6;

/// What was typed into the bar. Its `Debug` leaves the text out: people look for tokens and
/// passwords that way, too.
#[derive(Clone, PartialEq, Eq)]
pub struct Typed(pub String);

impl fmt::Debug for Typed {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Typed(..)")
    }
}

/// What the bar and its tasks send.
#[derive(Debug, Clone)]
pub enum FindMsg {
    /// The stored `terminal.search`.
    On(bool),
    Input(Typed),
    Case(bool),
    Go {
        back: bool,
    },
    Close,
    /// A reading of the search with this number ended; `all`: everything there was.
    Read {
        search: u64,
        all: bool,
    },
    /// Escape was pressed and used by a widget: by the terminal, for its program, or not.
    Escape {
        in_terminal: bool,
    },
}

/// The search in the window's terminals.
#[derive(Default)]
pub(in crate::app) struct Find {
    /// `terminal.search` is off; on until the setting was read.
    pub(super) off: bool,
    pub(super) bar: Option<FindBar>,
    /// The number of the search begun last.
    searches: u64,
}

/// The open bar. It has no `Debug`: it holds the text.
pub(super) struct FindBar {
    pub(super) panel: PanelId,
    pub(super) terminal: TermId,
    pub(super) text: String,
    pub(super) case_sensitive: bool,
    /// The search for `text`; `None` while it is empty.
    pub(super) search: Option<Arc<TermSearch>>,
    pub(super) status: SearchStatus,
    number: u64,
    /// A reading runs; `again`: the terminal changed meanwhile.
    reading: bool,
    again: bool,
}

impl FindBar {
    /// Whether the bar lies at the terminal's bottom, away from the current match.
    pub(super) fn at_bottom(&self) -> bool {
        self.status.row.is_some_and(|row| row < COVERED_ROWS)
    }
}

/// `message` as the window's.
fn wrap(message: FindMsg) -> Message {
    Message::Terminal(TermMessage::Find(message))
}

/// Whether `key` is the switch of the search.
pub(in crate::app) fn concerns(key: &str) -> bool {
    key == TERMINAL_SEARCH_KEY
}

/// The stored switch.
async fn load(db: Db) -> bool {
    stored_bool(&db, TERMINAL_SEARCH_KEY).await
}

impl App {
    /// Reads `terminal.search`.
    pub(in crate::app) fn find_task(&self) -> Task<Message> {
        let Some(db) = self.db.clone() else {
            return Task::none();
        };
        Task::perform(load(db), |on| wrap(FindMsg::On(on)))
    }

    /// Whether the terminals can be searched.
    pub(in crate::app) fn find_is_on(&self) -> bool {
        !self.terms.find.off
    }

    /// The chords the open terminals leave to the window: the keymap or the switch changed.
    pub(in crate::app) fn reserve_terminal_keys(&mut self) {
        let on = self.find_is_on();
        let reserved = term::reserved_keys(&self.keymap, on);
        for widget in self.terms.widgets.values_mut() {
            widget.set_reserved(reserved.clone(), term::cmd_f_finds(on));
        }
    }

    /// `terminal.find`: the bar over `terminal`, which a panel shows, with the keyboard in its
    /// field. Switched off, the status line says where the switch is.
    pub(in crate::app) fn open_find(&mut self, terminal: TermId) -> Vec<Effect> {
        if !self.find_is_on() {
            self.info = Some(t!("terminal.find.off").to_owned());
            return Vec::new();
        }
        let shown = PanelId::BOTH
            .into_iter()
            .find(|panel| self.shown_terminal(*panel) == Some(terminal));
        let Some(panel) = shown else {
            return Vec::new();
        };
        if self.find_terminal() != Some(terminal) {
            self.drop_find();
            self.terms.find.bar = Some(FindBar {
                panel,
                terminal,
                text: String::new(),
                case_sensitive: false,
                search: None,
                status: SearchStatus::default(),
                number: 0,
                reading: false,
                again: false,
            });
        }
        vec![Effect::Task(
            operation::focus(FIELD_ID).chain(operation::select_all(FIELD_ID)),
        )]
    }

    /// The terminal the bar is open over.
    pub(in crate::app) fn find_terminal(&self) -> Option<TermId> {
        self.terms.find.bar.as_ref().map(|bar| bar.terminal)
    }

    /// Closes the bar; the marks go, and the keyboard stays where it is.
    pub(super) fn drop_find(&mut self) {
        let Some(bar) = self.terms.find.bar.take() else {
            return;
        };
        if let Some(search) = &bar.search {
            search.cancel();
        }
        if let Some(widget) = self.terms.widgets.get_mut(&bar.terminal) {
            widget.set_search(None);
        }
    }

    /// After a change the engine announced: a bar whose panel no longer shows its terminal goes.
    pub(in crate::app) fn find_follows(&mut self) {
        let stays = self
            .terms
            .find
            .bar
            .as_ref()
            .is_none_or(|bar| self.shown_terminal(bar.panel) == Some(bar.terminal));
        if !stays {
            self.drop_find();
        }
    }

    pub(super) fn on_find(&mut self, message: FindMsg) -> Vec<Effect> {
        match message {
            FindMsg::On(on) => {
                self.terms.find.off = !on;
                self.reserve_terminal_keys();
                if !on {
                    return self.close_find();
                }
            }
            FindMsg::Input(Typed(text)) => {
                if let Some(bar) = &mut self.terms.find.bar {
                    bar.text = text.chars().take(MAX_QUERY).collect();
                    return self.find_anew();
                }
            }
            FindMsg::Case(case_sensitive) => {
                if let Some(bar) = &mut self.terms.find.bar {
                    bar.case_sensitive = case_sensitive;
                    return self.find_anew();
                }
            }
            FindMsg::Go { back } => {
                if let Some(bar) = &self.terms.find.bar
                    && let Some(search) = &bar.search
                {
                    search.go(back);
                    self.show_found();
                }
            }
            FindMsg::Close | FindMsg::Escape { in_terminal: false } => return self.close_find(),
            FindMsg::Escape { in_terminal: true } => {}
            FindMsg::Read { search, all } => {
                let Some(bar) = &mut self.terms.find.bar else {
                    return Vec::new();
                };
                // An older search's: the text changed meanwhile.
                if bar.number != search {
                    return Vec::new();
                }
                bar.reading = false;
                let more = bar.again || !all;
                self.show_found();
                if more {
                    return self.find_read();
                }
            }
        }
        Vec::new()
    }

    /// The person closes the bar: the terminal has the keyboard again.
    fn close_find(&mut self) -> Vec<Effect> {
        let Some(panel) = self.terms.find.bar.as_ref().map(|bar| bar.panel) else {
            return Vec::new();
        };
        self.drop_find();
        vec![Effect::FocusTerminal(panel)]
    }

    /// Another text or another case: the search before ends, its current match is where the new
    /// one begins.
    fn find_anew(&mut self) -> Vec<Effect> {
        let Some(bar) = &mut self.terms.find.bar else {
            return Vec::new();
        };
        let before = bar.search.take();
        if let Some(before) = &before {
            before.cancel();
        }
        let query = SearchQuery {
            text: bar.text.clone(),
            case_sensitive: bar.case_sensitive,
        };
        bar.search = self
            .engine
            .terminal_session(bar.terminal)
            .and_then(|session| session.search(&query, before.as_deref()))
            .map(Arc::new);
        self.terms.find.searches += 1;
        bar.number = self.terms.find.searches;
        bar.reading = false;
        bar.again = false;
        bar.status = SearchStatus::default();
        if let Some(widget) = self.terms.widgets.get_mut(&bar.terminal) {
            widget.set_search(bar.search.clone());
        }
        self.find_read()
    }

    /// `terminal` has new output: it is read for the search in it, too.
    pub(super) fn find_redraw(&mut self, terminal: TermId) -> Vec<Effect> {
        if self.find_terminal() == Some(terminal) {
            self.find_read()
        } else {
            Vec::new()
        }
    }

    /// Reads what the terminal has new, beside the window's thread; one reading at a time.
    fn find_read(&mut self) -> Vec<Effect> {
        let Some(bar) = &mut self.terms.find.bar else {
            return Vec::new();
        };
        let Some(search) = bar.search.clone() else {
            return Vec::new();
        };
        if bar.reading {
            bar.again = true;
            return Vec::new();
        }
        bar.reading = true;
        bar.again = false;
        let number = bar.number;
        vec![Effect::Task(Task::perform(
            async move { search.refresh().await },
            move |all| {
                wrap(FindMsg::Read {
                    search: number,
                    all,
                })
            },
        ))]
    }

    /// The count and the marks as the search has them now.
    fn show_found(&mut self) {
        let Some(bar) = &mut self.terms.find.bar else {
            return;
        };
        if let Some(search) = &bar.search {
            bar.status = search.status();
        }
        if let Some(widget) = self.terms.widgets.get(&bar.terminal) {
            widget.redraw();
        }
    }

    /// The input the bar takes before the keymap, while its panel is the active one and no
    /// dialog, prompt or tree has the keys.
    pub(in crate::app) fn find_intercept(&mut self, message: &Message) -> Option<Vec<Effect>> {
        let bar = self.terms.find.bar.as_ref()?;
        let (panel, terminal) = (bar.panel, bar.terminal);
        // The separate tree beside the panel may have the keyboard, too (RC-100-88).
        let elsewhere = self.prompt.is_some() || self.dialog_open() || self.keyed_tree().is_some();
        if panel != self.active || elsewhere {
            return None;
        }
        match message {
            Message::Key(chord) => self.find_bar_key(chord),
            // The terminal uses Escape for its program; the bar's field lets go of the keyboard
            // with it. Which of them it was only the window's widgets know.
            Message::KeyCaptured(chord) if *chord == escape() => {
                let mut effects = self.on_key(chord.clone(), true);
                match self.terms.widgets.get(&terminal) {
                    Some(widget) => effects.push(Effect::Task(
                        operation::is_focused(widget.widget_id().clone())
                            .map(|in_terminal| wrap(FindMsg::Escape { in_terminal })),
                    )),
                    None => effects.extend(self.close_find()),
                }
                Some(effects)
            }
            // The bar takes the click into its field, so the terminal below does not hear of it
            // and would keep the keyboard as well.
            Message::Press if self.hovered.is_none_or(|over| over == panel) => {
                Some(vec![Effect::Task(keep_in_field(None))])
            }
            _ => None,
        }
    }

    /// A key no widget used: Enter, Shift+Enter, Tab and Escape are the bar's.
    fn find_bar_key(&mut self, chord: &Chord) -> Option<Vec<Effect>> {
        if let Some(effects) = field_walk::walk_key(chord) {
            return Some(effects);
        }
        if chord.ctrl || chord.alt {
            return None;
        }
        match (chord.key.as_str(), chord.shift) {
            ("Enter", back) => Some(self.on_find(FindMsg::Go { back })),
            ("Escape", false) => Some(self.close_find()),
            _ => None,
        }
    }
}

/// The keyboard to the bar's field alone when it has it, else to the widget `other`, if any.
pub(super) fn keep_in_field(other: Option<iced::widget::Id>) -> Task<Message> {
    operation::is_focused(FIELD_ID).then(move |in_field| match (in_field, &other) {
        (true, _) => operation::focus(FIELD_ID),
        (false, Some(other)) => operation::focus(other.clone()),
        (false, None) => Task::none(),
    })
}

#[cfg(test)]
#[path = "find_tests.rs"]
mod tests;
