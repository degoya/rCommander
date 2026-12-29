//! The questions of file-system and connection plugins in the window (RC-120-41, contract 0.9.0
//! `interface ask`): yes or no, one of up to sixteen options, a line of text.
//!
//! The engine announces an [`EngineEvent::PluginQuestion`] with the plugin's text ready to show -
//! one of a plugin at a time - and the plugin's call waits. The window shows the oldest one: the
//! title names the plugin, the plugin's words stand in a frame of their own, and a line of ours
//! says that they are the plugin's (`view.rs`), so it passes for no question of rCommander's.
//! Escape and the X dismiss; the engine's [`EngineEvent::PluginQuestionClosed`] closes a question
//! whose call ended. A key typed as the question appears answers nothing: Enter and Space work
//! [`KEYS_AFTER`] later, a click and Escape at once. The dialog has no access keys, as the trust
//! questions have none.
//!
//! The answer is the `GuiOnly` command `plugins.answer`. It goes out beside the window's job
//! queue ([`Effect::PluginAsk`]): the job in front of the queue may be the very one that waits
//! for it - a panel opening a folder of the plugin that asks.

mod view;

use std::time::{Duration, Instant};

use iced::widget::{Id, operation};
use rc_engine::{
    Chord, Command, Engine, EngineEvent,
    plugins::{MAX_PLUGIN_ANSWER_CHARS, PluginAnswer, PluginQuestion, PluginQuestionKind},
};

pub(super) use self::view::FIRST_ID;
use super::{
    App, Effect, Message,
    escape::{enter, escape},
    field_walk, scroll,
};

/// How long a question is on top before Enter and Space answer it, as an MCP call's (RC-110-80).
const KEYS_AFTER: Duration = Duration::from_secs(1);

/// What the dialog's controls say.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PluginAskMsg {
    /// An option of the question with this id was chosen, by a click or an arrow.
    Choose(u64, u32),
    /// Its text field changed.
    Input(u64, String),
    /// A click on a button of the question with this id.
    Press(u64, Button),
    /// Enter or Space on it: an answer once the question's keys work.
    Key(u64, Button),
    /// The engine took the answer, or why not.
    Sent(Result<(), &'static str>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    Yes,
    No,
    /// The option chosen or the text typed.
    Ok,
    Cancel,
}

/// The questions the window knows, and what the person did with the one on top.
#[derive(Debug, Default)]
pub(super) struct PluginAsk {
    /// Oldest first.
    questions: Vec<PluginQuestion>,
    top: Option<Top>,
}

/// The question on top.
#[derive(Debug)]
struct Top {
    id: u64,
    since: Instant,
    /// Whether its first control was given the keyboard.
    focused: bool,
    choice: Option<u32>,
    text: String,
}

/// An answer on its way to the engine, beside the job queue.
#[derive(Debug)]
pub struct PluginAskJob {
    question: u64,
    answer: PluginAnswer,
}

impl PluginAskJob {
    pub async fn run(self, engine: Engine) -> Message {
        let command = Command::AnswerPluginQuestion {
            question: self.question,
            answer: self.answer,
        };
        let result = engine.dispatch(command).await;
        let result = result.map(|_| ()).map_err(|error| error.code());
        Message::PluginAsk(PluginAskMsg::Sent(result))
    }
}

impl PluginAsk {
    /// The question on top with what the person did with it.
    fn shown(&self) -> Option<(&PluginQuestion, &Top)> {
        self.questions.first().zip(self.top.as_ref())
    }

    /// Whether a question is open.
    pub(super) fn asks(&self) -> bool {
        !self.questions.is_empty()
    }

    /// The oldest question comes on top, untouched, unless it is there already.
    fn follow(&mut self) {
        let first = self.questions.first();
        if self.top.as_ref().map(|top| top.id) == first.map(|question| question.id) {
            return;
        }
        self.top = first.map(|question| Top {
            id: question.id,
            since: Instant::now(),
            focused: false,
            choice: None,
            text: match &question.kind {
                PluginQuestionKind::Text { default } => default.clone(),
                PluginQuestionKind::Confirm | PluginQuestionKind::Choice { .. } => String::new(),
            },
        });
    }

    /// The keyboard to the first control of a question new on top: No, the options or the field.
    fn focus(&mut self) -> Vec<Effect> {
        match &mut self.top {
            Some(top) if !top.focused => {
                top.focused = true;
                vec![Effect::Task(operation::focus(Id::new(FIRST_ID)))]
            }
            _ => Vec::new(),
        }
    }

    /// What `button` answers the question on top; `None` for OK without an option.
    fn answer(&self, button: Button) -> Option<PluginAnswer> {
        let (question, top) = self.shown()?;
        match (button, &question.kind) {
            (Button::Yes, _) => Some(PluginAnswer::Confirm(true)),
            (Button::No, _) => Some(PluginAnswer::Confirm(false)),
            (Button::Cancel, _) => Some(PluginAnswer::Dismiss),
            (Button::Ok, PluginQuestionKind::Text { .. }) => {
                Some(PluginAnswer::Text(top.text.clone()))
            }
            (Button::Ok, _) => top.choice.map(PluginAnswer::Choice),
        }
    }

    /// The button Enter presses with none under the ring: No, else OK.
    fn default_button(&self) -> Option<(u64, Button)> {
        let (question, _) = self.shown()?;
        let button = match question.kind {
            PluginQuestionKind::Confirm => Button::No,
            PluginQuestionKind::Choice { .. } | PluginQuestionKind::Text { .. } => Button::Ok,
        };
        Some((question.id, button))
    }
}

impl App {
    /// The questions' share of every message: the engine's question events, missed events, and
    /// while a question is open every key and click. `None` for a message it leaves to the rest.
    pub(super) fn plugin_ask_intercept(&mut self, message: &Message) -> Option<Vec<Effect>> {
        let asks = &mut self.plugin_ask;
        match message {
            Message::Engine(EngineEvent::PluginQuestion { question }) => {
                if !asks.questions.iter().any(|open| open.id == question.id) {
                    asks.questions.push((**question).clone());
                }
                asks.follow();
                Some(asks.focus())
            }
            Message::Engine(EngineEvent::PluginQuestionClosed { question }) => {
                asks.questions.retain(|open| open.id != *question);
                asks.follow();
                Some(asks.focus())
            }
            // A question that comes on top here gets the keyboard with the next key.
            Message::EngineLagged => {
                asks.questions = self.engine.plugin_questions();
                asks.follow();
                None
            }
            _ if !asks.asks() => None,
            Message::Key(chord) | Message::KeyCaptured(chord) if *chord == escape() => {
                let id = asks.top.as_ref()?.id;
                Some(self.press_plugin_ask(id, Button::Cancel))
            }
            Message::Key(chord) => Some(self.plugin_ask_key(chord)),
            Message::KeyCaptured(_) | Message::Press => Some(Vec::new()),
            _ => None,
        }
    }

    /// A key no control took: Tab walks the ring, Enter presses the default button.
    fn plugin_ask_key(&mut self, chord: &Chord) -> Vec<Effect> {
        let focus = self.plugin_ask.focus();
        if !focus.is_empty() {
            return focus;
        }
        if *chord == enter() {
            let button = self.plugin_ask.default_button();
            return button.map_or_else(Vec::new, |(id, button)| {
                self.on_plugin_ask(PluginAskMsg::Key(id, button))
            });
        }
        field_walk::walk_key(chord).unwrap_or_default()
    }

    /// A control of the dialog.
    pub(super) fn on_plugin_ask(&mut self, message: PluginAskMsg) -> Vec<Effect> {
        match message {
            PluginAskMsg::Choose(id, _) | PluginAskMsg::Input(id, _)
                if self.plugin_ask.top.as_ref().is_none_or(|top| top.id != id) =>
            {
                Vec::new()
            }
            PluginAskMsg::Choose(_, index) => self.choose_plugin_option(index),
            PluginAskMsg::Input(_, text) => {
                if let Some(top) = self.plugin_ask.top.as_mut() {
                    top.text = text.chars().take(MAX_PLUGIN_ANSWER_CHARS).collect();
                }
                Vec::new()
            }
            PluginAskMsg::Press(id, button) => self.press_plugin_ask(id, button),
            PluginAskMsg::Key(id, button) => {
                let works = |top: &Top| top.since.elapsed() >= KEYS_AFTER;
                if self.plugin_ask.top.as_ref().is_some_and(works) {
                    self.press_plugin_ask(id, button)
                } else {
                    Vec::new()
                }
            }
            // The call ended a moment before the answer: there is nothing to tell the person.
            PluginAskMsg::Sent(result) => {
                if let Err(code) = result {
                    tracing::debug!(code, "a plugin's question was over before its answer");
                }
                Vec::new()
            }
        }
    }

    /// The option `index` chosen, and in view.
    fn choose_plugin_option(&mut self, index: u32) -> Vec<Effect> {
        let asks = &mut self.plugin_ask;
        let count = match asks.questions.first().map(|question| &question.kind) {
            Some(PluginQuestionKind::Choice { options }) => options.len(),
            _ => 0,
        };
        let at = usize::try_from(index).unwrap_or(usize::MAX);
        match asks.top.as_mut() {
            Some(top) if at < count => {
                top.choice = Some(index);
                vec![scroll::keep_in_view(view::OPTIONS_ID, at, count)]
            }
            _ => Vec::new(),
        }
    }

    /// Sends what `button` answers. The question leaves the dialog at once, so a second click
    /// cannot answer it again or the next one.
    fn press_plugin_ask(&mut self, id: u64, button: Button) -> Vec<Effect> {
        let asks = &mut self.plugin_ask;
        if asks.top.as_ref().is_none_or(|top| top.id != id) {
            return Vec::new();
        }
        let Some(answer) = asks.answer(button) else {
            return Vec::new();
        };
        asks.questions.retain(|open| open.id != id);
        asks.follow();
        let job = PluginAskJob {
            question: id,
            answer,
        };
        let mut effects = vec![Effect::PluginAsk(Box::new(job))];
        effects.extend(asks.focus());
        effects
    }
}

#[cfg(test)]
#[path = "plugin_ask_tests.rs"]
mod tests;
