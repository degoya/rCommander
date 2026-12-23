//! The questions a file-system or connection plugin puts to the person in the window
//! (RC-120-41, `docs/plugins.md` "Questions"): what stands behind [`rc_plugin_host::Asker`].
//!
//! A plugin names a code of its own locales; [`Engine::plugin_asker`] turns it into that plugin's
//! text in the window's language, cleaned (`ask_text.rs`), files a [`PluginQuestion`] and waits. The
//! window answers with the command `plugins.answer`, which is `GuiOnly`, and a call MCP makes gets
//! an asker that asks nobody: MCP neither sees nor answers a question.
//!
//! One question of a plugin is shown at a time, its next one when that one ended. A question ends
//! as dismissed when no window is there or the window leaves ([`Engine::end_plugin_questions`]),
//! when the installed plugins change, when they are switched off, and when the call that asked is
//! dropped - a cancelled job, a caller that is gone; [`EngineEvent::PluginQuestionClosed`] closes
//! the dialog. What a person typed is in no log, no `Debug` and no outcome.

use std::{
    fmt,
    sync::{Arc, Mutex, MutexGuard, Weak},
};

use async_trait::async_trait;
use rc_plugin_api::filesystem::{MAX_CHOICES, Prompt};
use rc_plugin_host::{Asker, NobodyAsks, PluginType};
use serde::{Deserialize, Serialize};
use tokio::sync::oneshot;

use crate::{
    Engine, EngineError, EngineEvent, Inner, Outcome, PluginAdminError, PluginsOutcome, read_guard,
    recover::LockOrRecover as _, settings::PLUGINS_ENABLED_KEY,
};

#[path = "ask_text.rs"]
mod text;
use text::Texts;

/// How many questions of one plugin wait at most; another one is dismissed at once.
pub const MAX_PLUGIN_QUESTIONS: usize = 8;

/// How many characters a person may type as an answer; a plugin's default is cut to it.
pub const MAX_PLUGIN_ANSWER_CHARS: usize = 1024;

/// How often the texts are read again when the plugins change while they are read.
const TRIES: usize = 3;

/// A plugin's question waiting for the person.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginQuestion {
    /// The id the answer names.
    pub id: u64,
    /// The plugin's id.
    pub plugin: String,
    /// The plugin's name.
    pub name: String,
    /// The question in the plugin's words; `None` when its locales have no text for the code.
    pub text: Option<String>,
    pub kind: PluginQuestionKind,
}

/// What a question wants to know.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PluginQuestionKind {
    /// Yes or no.
    Confirm,
    /// One of these, in the plugin's words; `None` for one its locales have no text for.
    Choice { options: Vec<Option<String>> },
    /// A line of text, with what the field holds at first.
    Text { default: String },
}

impl PluginQuestionKind {
    /// Whether `answer` is one this question takes.
    fn takes(&self, answer: &PluginAnswer) -> bool {
        match (self, answer) {
            (_, PluginAnswer::Dismiss) | (Self::Confirm, PluginAnswer::Confirm(_)) => true,
            (Self::Choice { options }, PluginAnswer::Choice(index)) => {
                usize::try_from(*index).is_ok_and(|index| index < options.len())
            }
            (Self::Text { .. }, PluginAnswer::Text(text)) => {
                text.chars().count() <= MAX_PLUGIN_ANSWER_CHARS
            }
            _ => false,
        }
    }
}

/// The person's answer.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PluginAnswer {
    Confirm(bool),
    /// The index of the option chosen.
    Choice(u32),
    Text(String),
    /// Escape, the X: no answer.
    Dismiss,
}

/// Without the text typed: a command's `Debug` may reach a log.
impl fmt::Debug for PluginAnswer {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Confirm(yes) => formatter.debug_tuple("Confirm").field(yes).finish(),
            Self::Choice(index) => formatter.debug_tuple("Choice").field(index).finish(),
            Self::Text(_) => formatter.write_str("Text(<redacted>)"),
            Self::Dismiss => formatter.write_str("Dismiss"),
        }
    }
}

/// What a plugin asks, before its codes are texts.
enum Asked {
    Confirm,
    Choice(Vec<Prompt>),
    Text(Option<String>),
}

/// The open questions of every plugin, each with the channel its call waits on.
#[derive(Default)]
pub(crate) struct PluginAskDesk {
    inner: Mutex<Desk>,
}

#[derive(Default)]
struct Desk {
    next_id: u64,
    /// Counted up whenever the plugins change: a text read before is read again.
    changes: u64,
    /// The window left; nobody answers any more.
    gone: bool,
    /// In the order they were asked.
    open: Vec<Open>,
    /// Plugins the tests pretend are installed, by id.
    #[cfg(test)]
    installed: std::collections::BTreeMap<String, Texts>,
}

struct Open {
    question: PluginQuestion,
    /// Announced to the window; the others wait for an earlier question of their plugin.
    shown: bool,
    reply: oneshot::Sender<PluginAnswer>,
}

impl PluginAskDesk {
    fn lock(&self) -> MutexGuard<'_, Desk> {
        self.inner.lock_or_recover("plugins.ask")
    }
}

/// Takes a question back when the call waiting on it is dropped.
struct TakeBack {
    engine: Weak<Inner>,
    id: u64,
}

impl Drop for TakeBack {
    fn drop(&mut self) {
        if let Some(inner) = self.engine.upgrade() {
            Engine { inner }.take_back_plugin_question(self.id);
        }
    }
}

/// One plugin's way to the window. It holds the engine weakly: a question does not keep it alive.
struct PluginAsker {
    engine: Weak<Inner>,
    plugin: String,
}

impl PluginAsker {
    async fn ask(&self, question: Prompt, asked: Asked) -> Option<PluginAnswer> {
        if read_guard::from_mcp() {
            return None;
        }
        let engine = Engine {
            inner: self.engine.upgrade()?,
        };
        let (take_back, answer) = engine
            .file_plugin_question(&self.plugin, &question, &asked)
            .await?;
        drop(engine);
        let answer = answer.await.ok();
        drop(take_back);
        answer
    }
}

#[async_trait]
impl Asker for PluginAsker {
    async fn confirm(&self, question: Prompt) -> bool {
        matches!(
            self.ask(question, Asked::Confirm).await,
            Some(PluginAnswer::Confirm(true))
        )
    }

    async fn choice(&self, question: Prompt, options: Vec<Prompt>) -> Option<u32> {
        if options.is_empty() || options.len() > MAX_CHOICES {
            return None;
        }
        match self.ask(question, Asked::Choice(options)).await {
            Some(PluginAnswer::Choice(index)) => Some(index),
            _ => None,
        }
    }

    async fn text(&self, question: Prompt, default: Option<String>) -> Option<String> {
        match self.ask(question, Asked::Text(default)).await {
            Some(PluginAnswer::Text(text)) => Some(text),
            _ => None,
        }
    }
}

impl Engine {
    /// Who answers the questions of the plugin with the id `plugin` during a call: the person in
    /// the window, or nobody for a call MCP makes. A job MCP started runs outside its dispatch;
    /// it takes [`NobodyAsks`] itself.
    pub(crate) fn plugin_asker(&self, plugin: &str) -> Arc<dyn Asker> {
        if read_guard::from_mcp() {
            return Arc::new(NobodyAsks);
        }
        Arc::new(PluginAsker {
            engine: Arc::downgrade(&self.inner),
            plugin: plugin.to_owned(),
        })
    }

    /// The questions the window shows now, oldest first and one of each plugin: what a window
    /// that missed events reads again.
    #[must_use]
    pub fn plugin_questions(&self) -> Vec<PluginQuestion> {
        let desk = self.inner.plugin_asks.lock();
        desk.open
            .iter()
            .filter(|open| open.shown)
            .map(|open| open.question.clone())
            .collect()
    }

    /// The window leaves: every question ends as dismissed, and no other one is asked.
    pub fn end_plugin_questions(&self) {
        self.inner.plugin_asks.lock().gone = true;
        self.close_plugin_questions();
    }

    /// The plugins changed or were switched off: what they asked is over (called by `publish`).
    pub(crate) fn plugin_ask_notes(&self, event: &EngineEvent) {
        let changed = match event {
            EngineEvent::PluginsChanged => true,
            EngineEvent::SettingChanged { key } => key == PLUGINS_ENABLED_KEY,
            _ => false,
        };
        if changed {
            self.close_plugin_questions();
        }
    }

    /// `plugins.answer`: the person's answer to the question shown; the plugin's call goes on.
    pub(crate) fn answer_plugin_question(
        &self,
        id: u64,
        answer: PluginAnswer,
    ) -> Result<Outcome, EngineError> {
        let mut desk = self.inner.plugin_asks.lock();
        let at = desk
            .open
            .iter()
            .position(|open| {
                open.shown && open.question.id == id && open.question.kind.takes(&answer)
            })
            .ok_or(PluginAdminError::QuestionNotFound { question: id })?;
        self.end_question(&mut desk, at, answer);
        Ok(Outcome::Plugins(Box::new(PluginsOutcome::Answered {
            question: id,
        })))
    }

    /// Reads the plugin's texts and files its question; `None` when nobody can be asked.
    async fn file_plugin_question(
        &self,
        plugin: &str,
        question: &Prompt,
        asked: &Asked,
    ) -> Option<(TakeBack, oneshot::Receiver<PluginAnswer>)> {
        for _ in 0..TRIES {
            let changes = {
                let desk = self.inner.plugin_asks.lock();
                if desk.gone || !self.has_window() {
                    return None;
                }
                desk.changes
            };
            let texts = self.asking_plugin(plugin).await?;
            let (name, text, kind) = texts.question(question, asked);
            let filled = PluginQuestion {
                id: 0,
                plugin: plugin.to_owned(),
                name,
                text,
                kind,
            };
            match self.file_question(filled, changes) {
                Filed::Waits(id, answer) => {
                    let engine = Arc::downgrade(&self.inner);
                    return Some((TakeBack { engine, id }, answer));
                }
                Filed::Refused => return None,
                Filed::Outdated => {}
            }
        }
        None
    }

    /// The name and the texts of the installed plugin `id`, while it is switched on and of a kind
    /// that may ask.
    async fn asking_plugin(&self, id: &str) -> Option<Texts> {
        #[cfg(test)]
        if let Some(texts) = self.inner.plugin_asks.lock().installed.get(id) {
            return Some(texts.clone());
        }
        for kind in [PluginType::Filesystem, PluginType::Connection] {
            let packages = self.installed_of(kind).await;
            if let Some(package) = packages.iter().find(|one| one.manifest.id == id) {
                let locales = package.version_dir.join("locales");
                let language = self.fields_language().await;
                return Some(Texts::read(&package.manifest.name, &locales, &language).await);
            }
        }
        None
    }

    /// Puts `question` on the desk, its texts read when `changes` was counted.
    fn file_question(&self, mut question: PluginQuestion, changes: u64) -> Filed {
        let mut desk = self.inner.plugin_asks.lock();
        if desk.changes != changes {
            return Filed::Outdated;
        }
        let waiting = desk
            .open
            .iter()
            .filter(|open| open.question.plugin == question.plugin)
            .count();
        if desk.gone || waiting >= MAX_PLUGIN_QUESTIONS {
            return Filed::Refused;
        }
        desk.next_id += 1;
        question.id = desk.next_id;
        let (id, plugin) = (question.id, question.plugin.clone());
        let (reply, answer) = oneshot::channel();
        desk.open.push(Open {
            question,
            shown: false,
            reply,
        });
        self.show_question_of(&mut desk, &plugin);
        Filed::Waits(id, answer)
    }

    /// Announces the plugin's first question, unless it is shown already. Announced under the
    /// desk's lock, as every end is: no end overtakes its question.
    fn show_question_of(&self, desk: &mut Desk, plugin: &str) {
        let first = desk
            .open
            .iter_mut()
            .find(|open| open.question.plugin == plugin);
        if let Some(open) = first
            && !open.shown
        {
            open.shown = true;
            self.publish(EngineEvent::PluginQuestion {
                question: Box::new(open.question.clone()),
            });
        }
    }

    /// Ends the question at `at` with `answer` and shows the plugin's next one.
    fn end_question(&self, desk: &mut Desk, at: usize, answer: PluginAnswer) {
        let open = desk.open.remove(at);
        // The call may have ended a moment ago; then the answer reaches nobody.
        let _ = open.reply.send(answer);
        if open.shown {
            self.publish(EngineEvent::PluginQuestionClosed {
                question: open.question.id,
            });
        }
        self.show_question_of(desk, &open.question.plugin);
    }

    fn take_back_plugin_question(&self, id: u64) {
        let mut desk = self.inner.plugin_asks.lock();
        if let Some(at) = desk.open.iter().position(|open| open.question.id == id) {
            self.end_question(&mut desk, at, PluginAnswer::Dismiss);
        }
    }

    /// Every open question ends as dismissed.
    fn close_plugin_questions(&self) {
        let mut desk = self.inner.plugin_asks.lock();
        desk.changes += 1;
        for open in std::mem::take(&mut desk.open) {
            let _ = open.reply.send(PluginAnswer::Dismiss);
            if open.shown {
                self.publish(EngineEvent::PluginQuestionClosed {
                    question: open.question.id,
                });
            }
        }
    }
}

/// What became of a question put on the desk.
enum Filed {
    /// It waits under this id.
    Waits(u64, oneshot::Receiver<PluginAnswer>),
    /// The plugin has too many open, or the window left.
    Refused,
    /// The plugins changed since its texts were read.
    Outdated,
}

#[cfg(test)]
#[path = "ask_tests.rs"]
mod tests;
