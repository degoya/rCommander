//! The connection a trust question stopped (RC-110-37 for certificates and plain FTP, RC-130-101
//! for SSH host keys): the window's own attempt waits for the person's answer instead of failing,
//! and a yes runs it again.
//!
//! A window job ([`crate::app::run_job`]) or a job for the operations queue
//! ([`crate::app::file_ops::Submit`]) refused with a filed question comes back as
//! [`Message::Stopped`](crate::app::Message::Stopped) or with its `asked`: no error, the dialog
//! asks. A yes runs the attempt again - the refused command and those after it - while its panel
//! still shows what it showed then; a panel that moved meanwhile drops it, as "Cancel" does. The
//! connection manager's Connect, Test and "Set up key sign-in" wait the same way while the manager
//! is open; the quick connection and "Run command" keep the question in their own dialog.
//!
//! An MCP call never comes here: it fails with the code, and only a person decides in the window.

use rc_engine::{
    CertificateError, CertificateQuestionKind, Command, Engine, EngineError, PanelId, PanelView,
    VfsPath,
};

use crate::app::{
    App, Effect,
    connections::{ConnMsg, KeySetupMsg, Then},
    file_ops::Submit,
    quick_connect::QuickMsg,
    ssh_exec::ExecMsg,
};

/// How many stopped attempts the window keeps at most, as many questions as it keeps.
const MAX_ATTEMPTS: usize = 32;

/// An open question of the engine's; each kind counts its own ids.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Asked {
    /// A certificate's, or a plain FTP login's password in clear.
    Certificate(u64),
    HostKey(u64),
}

/// The window's connection on `panel` that `question` stopped, with what runs it again.
#[derive(Debug, Clone)]
pub struct Stopped {
    pub question: Asked,
    pub panel: PanelId,
    pub again: Again,
}

/// What a stopped attempt runs again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Again {
    /// A window job: the refused command and those after it.
    Job(Vec<Command>),
    /// A job for the operations queue: a copy or a move onto a server.
    Ops(Box<Submit>),
    /// Connect, Test or "Set up key sign-in" of the connection manager.
    Manager(Then),
}

/// A connection attempt waiting for the answer to its question.
#[derive(Debug)]
struct Attempt {
    question: Asked,
    panel: PanelId,
    /// What the panel showed when the attempt failed; anything else at the answer drops it.
    at: (VfsPath, PanelView),
    again: Again,
}

/// The attempts the open questions stopped, oldest first.
#[derive(Debug, Default)]
pub struct Attempts(Vec<Attempt>);

/// The open question a failed connection filed for a person: an unknown or changed host key, an
/// untrusted, changed or expired certificate, or a plain FTP login's password in clear. `None` for
/// any other failure and for a refusal whose question is no longer open.
pub fn asked(engine: &Engine, error: &EngineError) -> Option<Asked> {
    match error {
        EngineError::HostKeyUnknown {
            host,
            port,
            fingerprint,
            ..
        }
        | EngineError::HostKeyChanged {
            host,
            port,
            fingerprint,
            ..
        } => engine
            .host_key_questions()
            .into_iter()
            .find(|question| {
                question.host == *host
                    && question.port == *port
                    && question.offered.fingerprint == *fingerprint
            })
            .map(|question| Asked::HostKey(question.id)),
        EngineError::Certificate(refusal) => {
            certificate_asked(engine, refusal).map(Asked::Certificate)
        }
        _ => None,
    }
}

/// The open certificate or plain FTP question of `refusal`.
fn certificate_asked(engine: &Engine, refusal: &CertificateError) -> Option<u64> {
    let (host, port, fingerprint) = match refusal {
        CertificateError::Unknown {
            host,
            port,
            fingerprint,
        }
        | CertificateError::Changed {
            host,
            port,
            fingerprint,
            ..
        }
        | CertificateError::Expired {
            host,
            port,
            fingerprint,
        } => (host, *port, Some(fingerprint)),
        // Its error does not say which server it is.
        CertificateError::Source { question, .. } => {
            let open = engine.certificate_questions();
            return question.filter(|id| open.iter().any(|question| question.id == *id));
        }
        CertificateError::Plaintext { host, port } => (host, *port, None),
        _ => return None,
    };
    engine
        .certificate_questions()
        .into_iter()
        .find(|question| {
            question.host == *host
                && question.port == port
                && match fingerprint {
                    Some(fingerprint) => {
                        question.kind != CertificateQuestionKind::Plaintext
                            && question.fingerprint == *fingerprint
                    }
                    None => question.kind == CertificateQuestionKind::Plaintext,
                }
        })
        .map(|question| question.id)
}

impl App {
    /// A connection the question of `stopped` stopped: the panel's status line stays quiet - the
    /// dialog asks - and the attempt waits for the answer.
    pub(in crate::app) fn trust_stopped(&mut self, stopped: Stopped) -> Vec<Effect> {
        let Stopped {
            question,
            panel,
            again,
        } = stopped;
        let state = &self.pane(panel).state;
        let at = (state.path.clone(), state.view);
        let attempts = &mut self.trust_attempts.0;
        attempts.push(Attempt {
            question,
            panel,
            at,
            again,
        });
        if attempts.len() > MAX_ATTEMPTS {
            attempts.remove(0);
        }
        Vec::new()
    }

    /// The engine took the answer to `question`, or no longer has it: its attempts go. With
    /// `connect` (a yes) each runs again whose place still shows what it showed then.
    pub(in crate::app) fn trust_answered(&mut self, question: Asked, connect: bool) -> Vec<Effect> {
        let (answered, kept): (Vec<Attempt>, Vec<Attempt>) =
            std::mem::take(&mut self.trust_attempts.0)
                .into_iter()
                .partition(|attempt| attempt.question == question);
        self.trust_attempts.0 = kept;
        let quick = self
            .quick
            .as_mut()
            .is_some_and(|dialog| dialog.asked.take_if(|asked| *asked == question).is_some());
        let exec = self
            .ssh_exec
            .as_mut()
            .is_some_and(|dialog| dialog.asked.take_if(|asked| *asked == question).is_some());
        if !connect {
            return Vec::new();
        }
        let mut effects = Vec::new();
        for attempt in answered {
            effects.extend(self.run_again(attempt));
        }
        if quick {
            effects.extend(self.on_quick_connect(QuickMsg::Confirm));
        }
        if exec {
            effects.extend(self.on_ssh_exec(ExecMsg::Run));
        }
        effects
    }

    /// Runs `attempt` again: the manager's while it is open, a panel's while the panel has not
    /// moved.
    fn run_again(&mut self, attempt: Attempt) -> Vec<Effect> {
        let state = &self.pane(attempt.panel).state;
        let unmoved = state.path == attempt.at.0 && state.view == attempt.at.1;
        match attempt.again {
            Again::Manager(then) => {
                let message = match then {
                    Then::Connect(id) => ConnMsg::Connect(id),
                    Then::Tested(id) => ConnMsg::Test(id),
                    Then::KeySetup(id) => ConnMsg::KeySetup(KeySetupMsg::Start(id)),
                    _ => return Vec::new(),
                };
                self.on_connections(message)
            }
            Again::Job(commands) if unmoved => vec![Effect::Dispatch(attempt.panel, commands)],
            Again::Ops(submit) if unmoved => vec![Effect::Ops(*submit)],
            Again::Job(_) | Again::Ops(_) => Vec::new(),
        }
    }
}

#[cfg(test)]
#[path = "retry_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "retry_host_key_tests.rs"]
mod host_key_tests;
