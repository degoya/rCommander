//! What the window does with an [`Effect`]: commands queued for the engine, tasks, the dialogs'
//! jobs; a click's commands; storing the tabs and the geometry before the app ends.

use std::future::Future;

use iced::Task;
use rc_engine::{Command, CursorTarget, Engine, EngineError, PanelId};

use super::{
    App, Effect, Job, Message,
    cert_trust::{self, Again, CertTrustMsg},
    connections::{ConnMsg, LoginPasswordMsg},
    database_dialog::DatabaseMsg,
    field_walk, file_ops, queue_window, window_state,
};
use crate::i18n::said::shown;

impl App {
    /// A click on `row` of `panel`, or a double-click with `open`: the panel becomes active, the
    /// cursor goes to the row, and a double-click opens it as Enter does - in this order, as one
    /// job. A double-click on `..` goes up.
    pub(super) fn pointing(&mut self, panel: PanelId, row: usize, open: bool) -> Effect {
        // The list takes the keyboard from its separate tree (RC-100-88) and from the preview
        // column (RC-120-39).
        self.tree.focus = false;
        self.viewers.dock.keys = false;
        let mut commands = Vec::with_capacity(3);
        if panel != self.active {
            commands.push(Command::SwitchActivePanel { panel: Some(panel) });
        }
        let pane = self.pane_mut(panel);
        let parent_row = pane.entry_index(row).is_none();
        if let Some(index) = pane.point_at(row) {
            commands.push(Command::SetCursor {
                panel: Some(panel),
                target: CursorTarget::Index(index),
            });
        }
        if open {
            commands.push(if parent_row {
                Command::Navigate {
                    panel: Some(panel),
                    path: "..".into(),
                }
            } else {
                Command::OpenFile {
                    panel: Some(panel),
                    path: None,
                }
            });
        }
        Effect::Dispatch(panel, commands)
    }

    pub(super) fn perform(&mut self, effect: Effect) -> Task<Message> {
        match effect {
            Effect::Dispatch(panel, commands) => {
                // The receiver lives as long as the window's subscriptions: a send fails only
                // while the app ends, when nothing is left to run anyway.
                let _ = self.jobs.send(Job { panel, commands });
                Task::none()
            }
            Effect::ShowTerminal(panel) => self.show_terminal(panel),
            Effect::FocusTerminal(panel) => self.focus_terminal(panel),
            Effect::Task(task) => task,
            Effect::WalkFields { back, then } => {
                let window = self.dialog_windows.keyboard();
                let walked = field_walk::walk(back, window);
                match then {
                    Some(then) => walked.chain(field_walk::focused(window).map(then)),
                    None => walked,
                }
            }
            Effect::FollowRing(then) => {
                field_walk::focused(self.dialog_windows.keyboard()).map(then)
            }
            Effect::FocusHere(id) => field_walk::focus_in(self.dialog_windows.keyboard(), id),
            Effect::Database(job) => Task::perform(job.run(self.engine.clone()), |result| {
                Message::Database(DatabaseMsg::Finished(Box::new(result)))
            }),
            Effect::HostKey(job) => Task::perform(job.run(self.engine.clone()), Message::HostKey),
            Effect::Ops(submit) => Task::perform(submit.run(self.engine.clone()), |done| {
                Message::FileOps(file_ops::FileOpsMsg::Submitted(Box::new(done)))
            }),
            Effect::Properties(job) => self.properties_task(job),
            Effect::Connections(job) => {
                Task::perform(job.run(self.engine.clone()), Message::Connections)
            }
            Effect::CertTrust(job) => {
                Task::perform(job.run(self.engine.clone()), Message::CertTrust)
            }
            Effect::MultiRename(call) => {
                Task::perform(call.run(self.engine.clone()), Message::MultiRename)
            }
            Effect::QueueList(call) => {
                Task::perform(call.run(self.engine.clone()), queue_window::answered)
            }
            Effect::TrustStore(call) => {
                Task::perform(call.run(self.engine.clone()), std::convert::identity)
            }
            Effect::Plugins(call) => {
                Task::perform(call.run(self.engine.clone()), std::convert::identity)
            }
            Effect::Tree(call) => {
                Task::perform(call.run(self.engine.clone()), std::convert::identity)
            }
            Effect::PluginAsk(job) => {
                Task::perform(job.run(self.engine.clone()), std::convert::identity)
            }
            Effect::VaultPassword(change) => {
                Task::perform(change.run(self.engine.clone()), std::convert::identity)
            }
        }
    }

    /// Stores the panels' tabs, the window's geometry and that of an open dialog window, as the
    /// window is now; nothing without a database. The quit runs it on its way out (`quit.rs`).
    pub(super) fn store_session(&self) -> impl Future<Output = ()> + Send + use<> {
        let db = self.db.clone();
        let geometry = self.window.geometry();
        let dialogs = self.dialog_windows.open_geometries();
        let engine = self.engine.clone();
        async move {
            let Some(db) = db else {
                return;
            };
            // Tabs and places that cannot be stored are only missing at the next start.
            if let Err(error) = engine.save_tabs().await {
                tracing::warn!(%error, "the panels' tabs were not stored");
            }
            for (dialog, at) in dialogs {
                if let Err(error) = db.set(dialog.key(), &at).await {
                    tracing::warn!(
                        key = dialog.key(),
                        %error,
                        "a dialog window's place was not stored"
                    );
                }
            }
            if let Err(error) = window_state::save(&db, geometry).await {
                tracing::warn!(
                    key = window_state::GEOMETRY_KEY,
                    %error,
                    "the window's place was not stored"
                );
            }
        }
    }
}

/// Runs a window job: [`Message::Done`] with the code of its first failure, or
/// [`Message::VaultRefused`] when a locked vault refused a command - with that command and those
/// after it, which the unlock prompt runs again once the master password opened the vault. A
/// connection a certificate or plain FTP question stopped comes back as
/// [`CertTrustMsg::Refused`] the same way, for the answer to run again (RC-110-37).
pub async fn run_job(engine: &Engine, job: Job) -> Message {
    let mut commands = job.commands.into_iter();
    while let Some(command) = commands.next() {
        // Kept for a refusal; a command is a few words.
        let again = command.clone();
        match engine.dispatch(command).await {
            Ok(_) => {}
            Err(error) if error.code() == "vault_locked" => {
                let retry = std::iter::once(again).chain(commands).collect();
                return Message::VaultRefused(job.panel, retry);
            }
            // The window asks for the password a login script sends (RC-120-76).
            Err(EngineError::LoginPasswordNeeded { connection, name }) => {
                return Message::Connections(ConnMsg::LoginPassword(LoginPasswordMsg::Needed {
                    connection,
                    name,
                    panel: job.panel,
                    commands: std::iter::once(again).chain(commands).collect(),
                }));
            }
            // That password is to be stored and there is no vault yet.
            Err(error)
                if error.code() == "vault_absent"
                    && matches!(again, Command::ProvidePassword(_)) =>
            {
                let retry = std::iter::once(again).chain(commands).collect();
                return Message::Connections(ConnMsg::LoginPassword(LoginPasswordMsg::NoVault(
                    job.panel, retry,
                )));
            }
            Err(error) => {
                if let Some(question) = cert_trust::asked(engine, &error) {
                    let again = std::iter::once(again).chain(commands).collect();
                    return Message::CertTrust(CertTrustMsg::Refused {
                        question,
                        panel: job.panel,
                        again: Again::Job(again),
                    });
                }
                // A folder the login user may not open is offered as root (RC-120-78).
                if let Some(folder) = super::tabs::refused_folder(&again, &error) {
                    let refused = super::tabs::RootMsg::Refused(job.panel, folder, error.code());
                    return Message::Tabs(super::tabs::TabsMessage::Root(refused));
                }
                return Message::Done(job.panel, Err(shown(&error)));
            }
        }
    }
    Message::Done(job.panel, Ok(()))
}

/// Runs `commands` one after the other on `engine`, stopping at the first failure; its code.
pub async fn run_in_order(engine: &Engine, commands: Vec<Command>) -> Result<(), &'static str> {
    for command in commands {
        engine
            .dispatch(command)
            .await
            .map_err(|error| shown(&error))?;
    }
    Ok(())
}
