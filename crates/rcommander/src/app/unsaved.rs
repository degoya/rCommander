//! Changes in an editor window that are not saved (RC-130-52): the one question the five editor
//! windows ask - the own commands, the button bars, the workspaces, the internal associations and
//! the login scripts - before they drop a draft that differs from what is stored: Save, Discard,
//! Cancel. The compare window asks the same about files (`compare/edit_keys.rs`).
//!
//! What was wanted - close, another row, another bar - waits as a [`Next`] in the window's
//! [`Question`]. Save stores the draft and goes on once the engine has answered; a save that is
//! refused or fails keeps the window, the draft and the error, and what waited is dropped. Discard
//! goes on at once. Cancel, Escape and F10 keep the draft. While the question is open the rest of
//! the window takes nothing; it is a card of its own (`theme::DIALOG_ID`), so Tab and the access
//! keys stay on its buttons.
//!
//! [`Stored`] tells whether a draft differs, by comparing: a text typed and typed back is no
//! change. It also numbers the saves, for the whole run, so an answer that comes late - to a window
//! closed and opened anew, to another row - is not taken for this draft's.
//!
//! Each window is an [`Editing`]: what it knows of its draft; the flow is here, once. Leaving the
//! app asks the same, one changed window at a time ([`App::unsaved_first`]).

use std::{
    fmt,
    sync::atomic::{AtomicU64, Ordering},
};

use iced::{
    Alignment, Element,
    widget::{Row, container},
};
use rc_engine::{Chord, Command};

use super::{
    App, Effect, Message, associations::AssocWindow, button_bar::BarWindow, cmdline, compare::Then,
    dialog_windows::DialogWindow, field_walk::KeyAction, login_scripts::Editor, quit::QuitMsg,
    user_commands::CommandsWindow, workspaces::WorkspaceWindow,
};
use crate::{
    i18n::t,
    theme::{self, Tokens, fit, focus::arrows, icon::Icon, layout, settle},
};

/// The number of the next save, over every window and for the whole run.
static NEXT_SAVE: AtomicU64 = AtomicU64::new(1);

/// What is stored of a draft, and the save of it under way.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Stored<T> {
    kept: T,
    /// The number of the save that runs and what it took along.
    sent: Option<(u64, T)>,
}

/// Without what the draft holds: a login script's text may be one nobody should read in a log.
impl<T> fmt::Debug for Stored<T> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Stored")
            .field("saving", &self.saving())
            .finish_non_exhaustive()
    }
}

impl<T> Stored<T> {
    pub fn new(kept: T) -> Self {
        Self { kept, sent: None }
    }

    /// What is stored.
    pub fn kept(&self) -> &T {
        &self.kept
    }

    /// Whether a save runs.
    pub fn saving(&self) -> bool {
        self.sent.is_some()
    }
}

impl<T: PartialEq> Stored<T> {
    /// Whether the draft `now` differs from what is stored.
    pub fn differs(&self, now: &T) -> bool {
        self.kept != *now
    }

    /// Whether the save that runs took the draft along as it is `now`.
    pub fn on_its_way(&self, now: &T) -> bool {
        self.sent.as_ref().is_some_and(|(_, sent)| sent == now)
    }

    /// A save of `now` starts: its number, which its answer names.
    pub fn send(&mut self, now: T) -> u64 {
        let number = NEXT_SAVE.fetch_add(1, Ordering::Relaxed);
        self.sent = Some((number, now));
        number
    }

    /// The number of the save under way.
    #[cfg(test)]
    pub fn number(&self) -> Option<u64> {
        self.sent.as_ref().map(|(number, _)| *number)
    }

    /// The save `number` was answered; `false`, and nothing changes, when it is not the one under
    /// way here.
    pub fn answered(&mut self, number: u64, stored: bool) -> bool {
        match self.sent.take() {
            Some((sent, draft)) if sent == number => {
                if stored {
                    self.kept = draft;
                }
                true
            }
            other => {
                self.sent = other;
                false
            }
        }
    }
}

/// What waits for the answer.
#[derive(Debug, Clone)]
pub enum Next<M> {
    /// The window's own message that would drop the draft.
    Step(M),
    /// The app ends: quit, install an update or start again.
    Leave(Then),
}

/// The question while it is asked.
#[derive(Debug, Clone)]
pub struct Question<M> {
    pub next: Next<M>,
    /// The save runs that `next` waits for; only Cancel answers then.
    pub saving: bool,
}

/// The question's answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    Save,
    Discard,
    Cancel,
}

/// An editor window with a draft.
pub trait Editing: Sized {
    /// The window's messages.
    type Msg;
    const KIND: DialogWindow;

    /// The window while it is open.
    fn of(app: &App) -> Option<&Self>;
    fn of_mut(app: &mut App) -> Option<&mut Self>;

    /// The question's place in the window.
    fn question(&self) -> Option<&Question<Self::Msg>>;
    fn question_mut(&mut self) -> &mut Option<Question<Self::Msg>>;

    /// Whether `step` drops changes that are not saved; `None`: the window goes, with all of it.
    fn loses(&self, step: Option<&Self::Msg>) -> bool;
    /// Whether the draft shown differs from what is stored.
    fn changed(&self) -> bool;
    /// Whether a save of the draft shown runs, and whether it took the draft along as it is.
    fn saving(&self) -> bool;
    fn on_its_way(&self) -> bool;

    /// The question comes: the draft it is about shows, and nothing lies over it.
    fn uncover(&mut self);
    /// The draft shown back to what is stored; a save under way is no longer its own.
    fn discard(&mut self);
    /// The keyboard back to the form after the question.
    fn back_to_form(&mut self) -> Vec<Effect>;

    /// Starts the save of the draft shown; one refused at once says why in the window.
    fn save(app: &mut App) -> Vec<Effect>;
    /// `step`, now that the draft is saved or dropped.
    fn run(app: &mut App, step: Self::Msg) -> Vec<Effect>;
}

impl App {
    /// The window's `message` on its way in: `Err` with what follows when the question keeps it -
    /// it is open, or `message` would drop changes and is asked about first.
    pub(in crate::app) fn unsaved_gate<E: Editing>(
        &mut self,
        message: E::Msg,
    ) -> Result<E::Msg, Vec<Effect>> {
        let Some(window) = E::of(self) else {
            return Ok(message);
        };
        if window.question().is_some() {
            return Err(Vec::new());
        }
        if window.loses(Some(&message)) {
            return Err(self.ask_unsaved::<E>(Next::Step(message)));
        }
        Ok(message)
    }

    /// The question before `next`; the keys are its own from now on, not a field's. A save that
    /// took the draft along already is waited for.
    pub(in crate::app) fn ask_unsaved<E: Editing>(&mut self, next: Next<E::Msg>) -> Vec<Effect> {
        let Some(window) = E::of_mut(self) else {
            return Vec::new();
        };
        window.uncover();
        let saving = window.on_its_way();
        *window.question_mut() = Some(Question { next, saving });
        vec![cmdline::unfocus_field()]
    }

    /// An answer to the question.
    pub(in crate::app) fn unsaved_answer<E: Editing>(&mut self, answer: Answer) -> Vec<Effect> {
        let Some(window) = E::of_mut(self) else {
            return Vec::new();
        };
        let Some(question) = window.question_mut().take() else {
            return Vec::new();
        };
        match answer {
            Answer::Cancel => window.back_to_form(),
            Answer::Discard if !question.saving => {
                window.discard();
                self.unsaved_go_on::<E>(question.next)
            }
            Answer::Save if !question.saving => {
                *window.question_mut() = Some(question);
                self.save_unsaved::<E>()
            }
            // The save runs already.
            Answer::Save | Answer::Discard => {
                *window.question_mut() = Some(question);
                Vec::new()
            }
        }
    }

    /// The window's save was answered: what waited for it follows, or is dropped when it failed.
    /// `None` when nothing waited.
    pub(in crate::app) fn unsaved_saved<E: Editing>(
        &mut self,
        stored: bool,
    ) -> Option<Vec<Effect>> {
        let window = E::of_mut(self)?;
        if !window.question()?.saving {
            return None;
        }
        // Changed since the save took it along, by a new button of a bar's menu say.
        if stored && window.changed() {
            return Some(self.save_unsaved::<E>());
        }
        let question = window.question_mut().take()?;
        Some(if stored {
            self.unsaved_go_on::<E>(question.next)
        } else {
            window.back_to_form()
        })
    }

    /// The save the question waits for; one refused at once ends the question.
    fn save_unsaved<E: Editing>(&mut self) -> Vec<Effect> {
        let mut effects = E::save(self);
        let Some(window) = E::of_mut(self) else {
            return effects;
        };
        if window.saving() {
            if let Some(question) = window.question_mut() {
                question.saving = true;
            }
        } else {
            *window.question_mut() = None;
            effects.extend(window.back_to_form());
        }
        effects
    }

    fn unsaved_go_on<E: Editing>(&mut self, next: Next<E::Msg>) -> Vec<Effect> {
        match next {
            Next::Step(step) => E::run(self, step),
            Next::Leave(then) => self.leave_again(then),
        }
    }

    /// Leaving the app wanted again after an answer: the next changed window asks, then the
    /// question about the jobs follows. A step of a window's own ([`Then::Close`]) leaves nothing.
    pub(in crate::app) fn leave_again(&mut self, then: Then) -> Vec<Effect> {
        let command = match then {
            Then::Quit => Command::Quit {},
            Then::Install => Command::InstallUpdate {},
            Then::Restart => {
                return self
                    .unsaved_first(then)
                    .unwrap_or_else(|| self.on_quit(QuitMsg::Restart(true)));
            }
            Then::Close | Then::Reload => return Vec::new(),
        };
        vec![Effect::Dispatch(self.active, vec![command])]
    }

    /// The question of the first window with changes not saved, that window in front, before
    /// `then` ends the app; `None` when nothing is unsaved.
    pub(in crate::app) fn unsaved_first(&mut self, then: Then) -> Option<Vec<Effect>> {
        self.compare_first(then)
            .or_else(|| self.editor_first::<Editor>(then))
            .or_else(|| self.editor_first::<BarWindow>(then))
            .or_else(|| self.editor_first::<CommandsWindow>(then))
            .or_else(|| self.editor_first::<WorkspaceWindow>(then))
            .or_else(|| self.editor_first::<AssocWindow>(then))
    }

    fn editor_first<E: Editing>(&mut self, then: Then) -> Option<Vec<Effect>> {
        if !E::of(self)?.loses(None) {
            return None;
        }
        let mut effects = self.ask_unsaved::<E>(Next::Leave(then));
        effects.extend(self.unsaved_to_front(E::KIND));
        Some(effects)
    }

    /// Whether an open window - the diff window, an editor window - has changes not saved.
    pub(in crate::app) fn any_unsaved(&self) -> bool {
        fn loses<E: Editing>(app: &App) -> bool {
            E::of(app).is_some_and(|window| window.loses(None))
        }
        self.compare_unsaved()
            || loses::<Editor>(self)
            || loses::<BarWindow>(self)
            || loses::<CommandsWindow>(self)
            || loses::<WorkspaceWindow>(self)
            || loses::<AssocWindow>(self)
    }
}

/// The window's input while the question is open, all of it the question's; `None` for a message
/// that is no input.
pub fn intercept(
    message: &Message,
    answer: impl FnOnce(Answer) -> Vec<Effect>,
) -> Option<Vec<Effect>> {
    Some(match KeyAction::of(message, key)? {
        KeyAction::Run(given) => answer(given),
        KeyAction::Walk(back) => vec![Effect::WalkFields { back, then: None }],
        KeyAction::Nothing | KeyAction::Follow => Vec::new(),
    })
}

/// Enter saves, unless a button of the question took it (`captured`); Escape - F10 and the X send
/// it too - cancels; Tab walks the buttons.
fn key(chord: &Chord, captured: bool) -> KeyAction<Answer> {
    if chord.key == "Escape" && chord.is_plain() {
        return KeyAction::Run(Answer::Cancel);
    }
    match KeyAction::ring(chord, captured) {
        Some(action) => action,
        None if chord.key == "Enter" && chord.is_plain() => KeyAction::Run(Answer::Save),
        None => KeyAction::Nothing,
    }
}

/// The question in the place of the window's row of buttons; `message` makes an answer the
/// window's. While the save runs only Cancel can be pressed.
pub fn view<'a, M>(
    question: &Question<M>,
    message: impl Fn(Answer) -> Message,
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    let answer = |answer| (!question.saving).then(|| message(answer));
    let row = Row::new()
        .push(fit::prose(t!("unsaved.ask")).color(tokens.accent_text))
        .push(layout::primary_icon_button(
            Icon::Save,
            t!("compare.answer_save"),
            answer(Answer::Save),
        ))
        .push(layout::secondary_icon_button(
            Icon::Undo,
            t!("compare.answer_discard"),
            answer(Answer::Discard),
        ))
        .push(layout::secondary_icon_button(
            Icon::Close,
            t!("compare.answer_cancel"),
            Some(message(Answer::Cancel)),
        ))
        .spacing(layout::BUTTON_SPACING)
        .align_y(Alignment::Center);
    settle::question(
        "unsaved",
        container(arrows::group(row)).id(theme::DIALOG_ID),
    )
}

#[cfg(test)]
#[path = "unsaved_cases.rs"]
pub mod cases;
#[cfg(test)]
#[path = "unsaved_tests.rs"]
mod tests;
