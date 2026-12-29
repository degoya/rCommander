//! The login-script editor (RC-050-08): the list of scripts, one script's steps to add, reorder
//! and remove, a pattern checked as it is typed, the secret a step sends, and a test run against
//! pasted sample output. A "Send secret" step without a password prompt before it is marked, as
//! the setting `login_scripts.warn_secret_prompt` says (RC-050-13).
//!
//! Like [`super::App::apply`], [`Editor::apply`] only changes state and answers what is left to
//! do ([`Action`]): an engine command to dispatch or a test run to start. The window runs it and
//! feeds the answer back as a [`Message`] (`login_scripts/window.rs`). Drawing is
//! `login_scripts/view.rs`.

mod draft;
mod unsaved;
mod vault;
mod view;
mod window;

use rc_engine::{
    Chord, Command, LoginScriptId, LoginScriptInfo, SecretParam, login_script::Rehearsal,
    login_script::TEMPLATES,
};
use rc_vault::{ExposeSecret as _, SecretString};

pub(crate) use self::vault::VaultMsg;
use crate::{
    app::{
        connections::VaultPrompt,
        unsaved::{Answer, Editing as _, Question, Stored},
    },
    i18n::t,
};

pub(crate) use draft::{Draft, SecretWarning, SourceChoice, StepKind, StepRow};

/// What the editor shows.
#[derive(Debug, Default)]
pub(crate) struct Editor {
    pub(crate) scripts: Vec<LoginScriptInfo>,
    pub(crate) draft: Draft,
    /// What is stored of the draft - of a new script what it starts with - and the save under
    /// way.
    stored: Stored<Draft>,
    /// The question before changes are dropped, while it is asked (RC-130-52).
    unsaved: Option<Question<Message>>,
    /// Sample output for the test run.
    pub(crate) sample: String,
    pub(crate) rehearsal: Option<Rehearsal>,
    /// The label and value of a secret to store with the script. The value is held as a
    /// secret (wiped on drop, never in `Debug`) and leaves the editor once it is stored.
    pub(crate) secret_label: String,
    pub(crate) secret_value: SecretString,
    /// The script whose secret is on its way to the vault.
    storing: Option<LoginScriptId>,
    /// The master-password prompt a refused secret opened (`login_scripts/vault.rs`).
    pub(super) vault: Option<VaultPrompt>,
    /// "Delete the login script?" is asked (RC-130-38).
    pub(crate) asking: bool,
    /// The code of the last failure, shown under the form.
    pub(crate) error: Option<String>,
    /// The setting `login_scripts.warn_secret_prompt`: a secret typed without a password prompt
    /// is marked (RC-050-13).
    pub(crate) warn_prompt: bool,
}

#[derive(Debug, Clone)]
pub(crate) enum Message {
    /// The scripts were read (`login_scripts.list`), or why not.
    Listed(Result<Vec<LoginScriptInfo>, &'static str>),
    Select(LoginScriptId),
    New,
    /// A new script from the template of this id.
    Template(&'static str),
    Name(String),
    StepTimeout(String),
    TotalTimeout(String),
    Add(StepKind),
    Remove(usize),
    Up(usize),
    Down(usize),
    /// The pattern of a `wait_for` or the text of a `send_text`.
    Text(usize, String),
    Timeout(usize, String),
    Newline(usize, bool),
    Source(usize, SourceChoice),
    Sleep(usize, String),
    Save,
    /// A script came back from the engine after the save of this number, or why not.
    Saved(u64, Result<LoginScriptInfo, &'static str>),
    /// A script came back after a secret of it was stored, or why not: only its secrets are
    /// taken over, the steps in the form stay as edited (RC-130-38).
    SecretStored(Result<LoginScriptInfo, &'static str>),
    /// The same after a secret was removed.
    SecretRemoved(Result<LoginScriptInfo, &'static str>),
    /// The master-password prompt under the secrets.
    Vault(VaultMsg),
    /// Asks first: the script takes its secrets and its place at the connections with it.
    Delete,
    /// The answer to the question.
    Confirm(bool),
    /// This script was deleted, or why not.
    Deleted(LoginScriptId, Result<(), &'static str>),
    SecretLabel(String),
    SecretValue(SecretString),
    StoreSecret,
    RemoveSecret(i64),
    Sample(String),
    Rehearse,
    Rehearsed(Result<Rehearsal, &'static str>),
    /// The setting `login_scripts.warn_secret_prompt`, read.
    WarnPrompt(bool),
    /// The editor closes: Escape, Close, the window's X.
    Close,
    /// The answer to the question before changes are dropped.
    Unsaved(Answer),
}

/// What the window does after a message.
#[derive(Debug)]
#[allow(
    clippy::large_enum_variant,
    reason = "one Action per click in the editor, handed on at once; boxing the Command buys nothing"
)]
pub(crate) enum Action {
    None,
    /// Run this `login_scripts.create` or `.update`; answer with [`Message::Saved`] and the
    /// number.
    Save(u64, Command),
    /// Run this command; answer with [`Message::SecretStored`] or [`Message::SecretRemoved`] after a change of its secrets,
    /// [`VaultMsg::Opened`] for the vault, [`Message::Deleted`] after
    /// `login_scripts.delete`, [`Message::Listed`] after `login_scripts.list`.
    Dispatch(Command),
    /// Run `rc_engine::login_script::rehearse` and answer with [`Message::Rehearsed`].
    Rehearse(rc_engine::LoginScript, String),
}

impl Editor {
    /// The command that fills the list when the editor opens.
    pub(crate) fn open() -> (Self, Action) {
        let editor = Self {
            warn_prompt: true,
            ..Self::default()
        };
        (editor, Action::Dispatch(Command::ListLoginScripts))
    }

    pub(crate) fn apply(&mut self, message: Message) -> Action {
        match message {
            Message::Listed(Ok(scripts)) => self.scripts = scripts,
            // The script in the form, clicked again, keeps its changes.
            Message::Select(id) if self.draft.id == Some(id) && self.changed() => {}
            Message::Select(id) => {
                if let Some(script) = self.scripts.iter().find(|script| script.id == id) {
                    self.start(Draft::from_script(script));
                }
            }
            Message::New => self.start(Draft::default()),
            Message::Template(id) => {
                if let Some(template) = TEMPLATES.iter().find(|template| template.id == id) {
                    self.start(Draft::from_template(template));
                }
            }
            Message::Name(name) => self.draft.name = name,
            Message::StepTimeout(value) => self.draft.step_timeout = value,
            Message::TotalTimeout(value) => self.draft.total_timeout = value,
            Message::Add(kind) => self.draft.steps.push(StepRow::new(kind)),
            Message::Remove(at) => {
                if at < self.draft.steps.len() {
                    self.draft.steps.remove(at);
                }
            }
            Message::Up(at) => {
                if at > 0 && at < self.draft.steps.len() {
                    self.draft.steps.swap(at - 1, at);
                }
            }
            Message::Down(at) => {
                if at + 1 < self.draft.steps.len() {
                    self.draft.steps.swap(at, at + 1);
                }
            }
            Message::Text(at, text) => self.with_step(at, |row| row.set_text(text)),
            Message::Timeout(at, value) => self.with_step(at, |row| row.timeout = value),
            Message::Newline(at, on) => self.with_step(at, |row| row.newline = on),
            Message::Source(at, source) => self.with_step(at, |row| row.source = source),
            Message::Sleep(at, value) => self.with_step(at, |row| row.ms = value),
            Message::Save => return self.save(),
            Message::Saved(number, answer) => self.saved(number, answer),
            Message::SecretStored(Ok(script)) => {
                self.storing = None;
                self.secret_label.clear();
                self.secret_value = SecretString::default();
                self.take_secrets(script);
            }
            Message::SecretStored(Err(code)) => {
                // Another script in the form meanwhile is not the one to store it with.
                if self.storing.take() == self.draft.id {
                    self.secret_refused(code);
                } else {
                    self.error = Some(code.to_owned());
                }
            }
            Message::SecretRemoved(Ok(script)) => self.take_secrets(script),
            Message::Vault(message) => return self.vault_message(message),
            Message::Delete => self.asking = self.draft.id.is_some(),
            Message::Confirm(yes) => {
                if std::mem::take(&mut self.asking)
                    && yes
                    && let Some(id) = self.draft.id
                {
                    return Action::Dispatch(Command::DeleteLoginScript { id });
                }
            }
            Message::Deleted(gone, Ok(())) => {
                self.scripts.retain(|script| script.id != gone);
                // Another script in the form meanwhile stays.
                if self.draft.id == Some(gone) {
                    self.start(Draft::default());
                }
            }
            Message::SecretLabel(label) => self.secret_label = label,
            Message::SecretValue(value) => self.secret_value = value,
            Message::StoreSecret => return self.store_secret(),
            Message::RemoveSecret(secret_id) => {
                if let Some(script_id) = self.draft.id {
                    return Action::Dispatch(Command::ClearLoginScriptSecret {
                        script_id,
                        secret_id,
                    });
                }
            }
            Message::Sample(sample) => self.sample = sample,
            Message::Rehearse => match self.draft.script() {
                Ok(script) => return Action::Rehearse(script, unescape(&self.sample)),
                Err(code) => self.error = Some(code.to_owned()),
            },
            Message::Rehearsed(Ok(rehearsal)) => self.rehearsal = Some(rehearsal),
            Message::WarnPrompt(on) => self.warn_prompt = on,
            Message::Listed(Err(code))
            | Message::SecretRemoved(Err(code))
            | Message::Deleted(_, Err(code))
            | Message::Rehearsed(Err(code)) => self.error = Some(code.to_owned()),
            // The window's (`login_scripts/window.rs`).
            Message::Close | Message::Unsaved(_) => {}
        }
        Action::None
    }

    /// The save `number` was answered; the answer to another script's save changes the list alone.
    fn saved(&mut self, number: u64, answer: Result<LoginScriptInfo, &'static str>) {
        let its_own = self.stored.answered(number, answer.is_ok());
        match answer {
            Ok(script) => {
                if its_own {
                    let typed_since = self.changed();
                    let kept = Draft::from_script(&script);
                    self.stored = Stored::new(kept.content());
                    if typed_since {
                        self.draft.id = kept.id;
                        self.draft.secrets = kept.secrets;
                    } else {
                        self.draft = kept;
                    }
                    self.error = None;
                }
                self.keep(script);
            }
            Err(code) if its_own => self.error = Some(code.to_owned()),
            Err(_) => {}
        }
    }

    /// The question's text while it is asked, with the script's stored name.
    fn question(&self) -> Option<String> {
        let id = self.draft.id.filter(|_| self.asking)?;
        let script = self.scripts.iter().find(|script| script.id == id)?;
        Some(t!("login_scripts.delete_question", name = script.name))
    }

    /// What a key answers while the question is asked - Enter or y deletes, Escape or n keeps -
    /// or the master password's prompt is open: Enter sends it, Escape drops it.
    fn answer(&self, chord: &Chord) -> Option<Message> {
        match chord.key.as_str() {
            "Enter" | "y" if self.asking && chord.is_plain() => Some(Message::Confirm(true)),
            "Escape" | "n" if self.asking && chord.is_plain() => Some(Message::Confirm(false)),
            "Enter" if self.vault.is_some() && chord.is_plain() => {
                Some(Message::Vault(VaultMsg::Submit))
            }
            "Escape" if self.vault.is_some() && chord.is_plain() => {
                Some(Message::Vault(VaultMsg::Cancel))
            }
            _ => None,
        }
    }

    /// The secrets of `script` as stored now; what the form holds else stays.
    fn take_secrets(&mut self, script: LoginScriptInfo) {
        if self.draft.id == Some(script.id) {
            self.draft.secrets.clone_from(&script.secrets);
        }
        self.keep(script);
        self.error = None;
    }

    /// Puts `script` as the engine keeps it into the list.
    fn keep(&mut self, script: LoginScriptInfo) {
        match self.scripts.iter_mut().find(|kept| kept.id == script.id) {
            Some(kept) => *kept = script,
            None => self.scripts.push(script),
        }
    }

    fn start(&mut self, draft: Draft) {
        self.stored = Stored::new(draft.content());
        self.unsaved = None;
        self.draft = draft;
        self.rehearsal = None;
        self.error = None;
        self.asking = false;
        self.vault = None;
    }

    fn with_step(&mut self, at: usize, change: impl FnOnce(&mut StepRow)) {
        if let Some(row) = self.draft.steps.get_mut(at) {
            change(row);
        }
    }

    /// `login_scripts.create` or `.update`; nothing while a field is invalid - the field shows
    /// why - or a save runs.
    fn save(&mut self) -> Action {
        if self.stored.saving() {
            return Action::None;
        }
        let script = match self.draft.script() {
            Ok(script) => script,
            Err(code) => {
                self.error = Some(code.to_owned());
                return Action::None;
            }
        };
        let command = match self.draft.id {
            Some(id) => Command::UpdateLoginScript {
                id,
                patch: rc_engine::LoginScriptPatch {
                    name: Some(self.draft.name.clone()),
                    steps: Some(script.steps),
                    step_timeout_ms: Some(script.step_timeout_ms),
                    total_timeout_ms: Some(script.total_timeout_ms),
                },
            },
            None => Command::CreateLoginScript {
                script: rc_engine::LoginScriptDraft {
                    name: self.draft.name.clone(),
                    steps: script.steps,
                    step_timeout_ms: Some(script.step_timeout_ms),
                    total_timeout_ms: Some(script.total_timeout_ms),
                },
            },
        };
        Action::Save(self.stored.send(self.draft.content()), command)
    }

    /// `login_scripts.set_secret` for a saved script; label and value stay typed until the engine
    /// stored them, so a locked vault costs no typing.
    fn store_secret(&mut self) -> Action {
        let Some(script_id) = self.draft.id else {
            self.error = Some("login_script_not_saved".to_owned());
            return Action::None;
        };
        if self.storing.is_some() {
            return Action::None;
        }
        self.storing = Some(script_id);
        let value = SecretParam::new(self.secret_value.expose_secret().to_owned());
        Action::Dispatch(Command::SetLoginScriptSecret {
            script_id,
            label: self.secret_label.clone(),
            value,
        })
    }
}

/// The sample as typed in one line, with `\n`, `\r`, `\t`, `\e` (escape) and `\\` turned into
/// what they stand for, so pasted output with its line breaks and colours can be tried.
pub(crate) fn unescape(sample: &str) -> String {
    let mut out = String::with_capacity(sample.len());
    let mut chars = sample.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some('t') => out.push('\t'),
            Some('e') => out.push('\u{1b}'),
            Some('\\') => out.push('\\'),
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

#[cfg(test)]
#[path = "login_scripts_tests.rs"]
mod tests;
