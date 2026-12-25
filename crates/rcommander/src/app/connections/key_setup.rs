//! "Set up key sign-in..." of a stored SSH connection (RC-130-82): the engine looks at the
//! server, the window shows where the key goes and the exact line, and only a person's yes
//! writes it. The question and then its result stand in place of the form. A vault that is
//! locked or not made yet is asked for first, as for a connect; the yes runs again after it.

use rc_engine::{
    Command, ConnectionId, KeySetupOutcome, KeySetupPlan, KeySetupReport, KeySetupStep, KeySignIn,
    Outcome,
};

use super::{
    ConnectionManager, Focus,
    jobs::Then,
    run,
    vault::{AfterVault, Ask, Retry},
};
use crate::{
    app::{App, Effect},
    i18n::{error_text, t},
};

/// The button the question and the result open with the ring on: Cancel, then Close.
pub(super) const SAFE_ID: &str = "rcommander.connections.key_setup_safe";

/// What stands in place of the form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeySetup {
    /// The question; `running` once it was answered with a yes.
    Asked {
        plan: Box<KeySetupPlan>,
        running: bool,
    },
    /// How it ended.
    Done(Box<KeySetupReport>),
}

/// What the button, the question and the result say.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeySetupMsg {
    /// The button under the form of this connection.
    Start(ConnectionId),
    /// The question's yes.
    Accept,
    /// The line into the clipboard.
    Copy,
    /// The question's Cancel, the result's Close.
    Leave,
}

impl ConnectionManager {
    /// The button, or a control of the question or the result.
    pub(super) fn on_key_setup(&mut self, message: KeySetupMsg) -> Vec<Effect> {
        match message {
            KeySetupMsg::Start(_) if self.testing || self.key_setup.is_some() => Vec::new(),
            KeySetupMsg::Start(id) => {
                // The server can take as long as its timeouts: the note says it is asked.
                self.testing = true;
                self.note = Some((t!("connections.key_setup.looking").to_owned(), false));
                vec![run(Then::KeySetup(id), Command::KeySetup { id })]
            }
            KeySetupMsg::Accept => {
                let Some(KeySetup::Asked { plan, running }) = self.key_setup.as_mut() else {
                    return Vec::new();
                };
                if std::mem::replace(running, true) {
                    return Vec::new();
                }
                let command = accept(plan.question);
                self.note = None;
                vec![run(Then::KeySetupAnswer, command)]
            }
            KeySetupMsg::Copy => {
                let line = match &self.key_setup {
                    Some(KeySetup::Asked { plan, .. }) => plan.line.clone(),
                    Some(KeySetup::Done(report)) => report.line.clone(),
                    None => return Vec::new(),
                };
                vec![Effect::Task(iced::clipboard::write(line))]
            }
            KeySetupMsg::Leave => self.leave_key_setup(),
        }
    }

    /// Takes the question away with a no, or the result; one that runs stays until its answer.
    pub(super) fn leave_key_setup(&mut self) -> Vec<Effect> {
        if matches!(self.key_setup, Some(KeySetup::Asked { running: true, .. })) {
            return Vec::new();
        }
        match self.key_setup.take() {
            Some(KeySetup::Asked { plan, .. }) => vec![decline(plan.question)],
            _ => Vec::new(),
        }
    }

    /// The master-password prompt a yes waited for was cancelled: the question can be answered
    /// again.
    pub(super) fn key_setup_waits(&mut self) {
        if let Some(KeySetup::Asked { running, .. }) = &mut self.key_setup {
            *running = false;
        }
    }

    /// The engine answered `connections.key_setup` or `connections.key_setup_answer`.
    pub(super) fn key_setup_answered(
        &mut self,
        then: Then,
        result: Result<Outcome, &'static str>,
    ) -> Vec<Effect> {
        let looked = matches!(then, Then::KeySetup(_));
        if looked {
            self.testing = false;
        }
        match result {
            Ok(Outcome::KeySetup(outcome)) => match *outcome {
                KeySetupOutcome::Asked(plan) => {
                    if self.key_setup.is_some() {
                        return vec![decline(plan.question)];
                    }
                    self.show_key_setup(KeySetup::Asked {
                        plan: Box::new(plan),
                        running: false,
                    })
                }
                KeySetupOutcome::Done(report) => {
                    self.show_key_setup(KeySetup::Done(Box::new(report)))
                }
                KeySetupOutcome::Dropped => Vec::new(),
            },
            Ok(_) => Vec::new(),
            Err(code) => {
                let ask = Ask::for_code(code);
                if let Some(effects) = ask.and_then(|ask| self.key_setup_vault(ask, then)) {
                    return effects;
                }
                // Without the vault the engine left the question open.
                self.key_setup_waits();
                self.note = Some(if looked || ask.is_some() {
                    (error_text(code), true)
                } else {
                    self.key_setup = None;
                    let error = error_text(code);
                    (t!("connections.key_setup.stopped", error = error), true)
                });
                Vec::new()
            }
        }
    }

    /// Shows the question or the result, the ring on its safe button.
    fn show_key_setup(&mut self, shown: KeySetup) -> Vec<Effect> {
        self.key_setup = Some(shown);
        self.note = None;
        self.focus = Focus::Tree;
        vec![super::keys::focus_id(SAFE_ID)]
    }

    /// The master-password prompt `ask`, which runs the refused command of `then` again; `None`
    /// when an open prompt runs something else already.
    fn key_setup_vault(&mut self, ask: Ask, then: Then) -> Option<Vec<Effect>> {
        let command = match (then, &self.key_setup) {
            (Then::KeySetup(id), _) => Command::KeySetup { id },
            (_, Some(KeySetup::Asked { plan, .. })) => accept(plan.question),
            _ => return None,
        };
        let retry = Retry::Manager(then, Box::new(command));
        match ask {
            Ask::Unlock => self.refused(retry),
            Ask::Create if self.prompt.is_none() && self.login_password.is_none() => {
                self.vault = Some(ask.state());
                Some(self.ask_vault(ask, AfterVault::Retry(retry)))
            }
            Ask::Create => None,
        }
    }
}

impl App {
    /// The engine answered after the manager was closed: a question nobody sees is a no, a result
    /// is told in the main window.
    pub(super) fn key_setup_unseen(
        &mut self,
        result: Result<Outcome, &'static str>,
    ) -> Vec<Effect> {
        let Ok(Outcome::KeySetup(outcome)) = result else {
            return Vec::new();
        };
        match *outcome {
            KeySetupOutcome::Asked(plan) => return vec![decline(plan.question)],
            KeySetupOutcome::Done(report) => {
                let ended = sign_in(&report.sign_in);
                self.info = Some(format!("{}: {ended}", report.name));
            }
            KeySetupOutcome::Dropped => {}
        }
        Vec::new()
    }
}

/// How the sign-in with the key alone ended.
pub(super) fn sign_in(sign_in: &KeySignIn) -> String {
    match sign_in {
        KeySignIn::Works => t!("connections.key_setup.sign_in.works").to_owned(),
        KeySignIn::Failed(code) => {
            t!(
                "connections.key_setup.sign_in.failed",
                error = error_text(code)
            )
        }
        KeySignIn::NotTried => t!("connections.key_setup.sign_in.not_tried").to_owned(),
    }
}

fn accept(question: u64) -> Command {
    Command::KeySetupAnswer {
        question,
        accept: true,
    }
}

fn decline(question: u64) -> Effect {
    run(
        Then::KeySetupAnswer,
        Command::KeySetupAnswer {
            question,
            accept: false,
        },
    )
}

/// Whether a yes adds the line; else it only tries the sign-in.
pub(super) fn adds(plan: &KeySetupPlan) -> bool {
    plan.step == KeySetupStep::Append
}

#[cfg(test)]
#[path = "key_setup_tests.rs"]
mod tests;
