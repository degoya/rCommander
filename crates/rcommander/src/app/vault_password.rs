//! Changing the master password (RC-080-68): a small dialog with the current password, the new
//! one and its repetition, each masked. Change sends the `GuiOnly` command
//! `vault.change_password`, which checks the current password and encrypts every stored secret
//! again under the new one - off the window's thread, as an [`Effect::VaultPassword`]. A new
//! password shorter than the engine's [`MIN_MASTER_PASSWORD_LEN`] or unlike its repetition is
//! refused in the dialog before anything is sent; a wrong current password shows the engine's
//! refusal (`error.vault_wrong_password`) under the fields. Done, the dialog says that backups
//! made before the change still open with the old password only, and the status line says the
//! password changed.
//!
//! It is offered only while a master password is set: on the settings' Vault page
//! ("Change master password...") and as a row of the command palette. MCP never gets here -
//! the command is `GuiOnly`. The typed passwords stay `SecretString`s, zeroized when dropped and
//! `[redacted]` in `Debug`; a card over the window, or a window of its own while the small
//! questions have theirs (`dialog_windows/questions.rs`, `Question::VaultPassword`).

use std::sync::atomic::{AtomicU64, Ordering};

use iced::{
    Element,
    widget::{Column, Id, column, operation},
};
use rc_engine::{
    Command, Engine, MIN_MASTER_PASSWORD_LEN, SecretParam, SystemAttempt, SystemOpening,
    SystemUnlockOff, SystemUnlockState, VaultStateKind,
};
use rc_vault::{ExposeSecret as _, SecretString};
use rcubes::{focus::Marked, input};

use super::{
    App, Effect, Message,
    escape::{enter, escape},
    field_walk,
};
use crate::{
    i18n::{error_text, t},
    theme::{self, Tokens, fit, icon::Icon, layout},
};

mod system;

/// The current password's field: the keyboard starts here.
pub const CURRENT_FIELD: &str = "rcommander.vault_password.current";
const NEW_FIELD: &str = "rcommander.vault_password.new";
const REPEAT_FIELD: &str = "rcommander.vault_password.repeat";

/// One of the three fields.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Which {
    Current,
    New,
    Repeat,
}

impl Which {
    fn id(self) -> &'static str {
        match self {
            Self::Current => CURRENT_FIELD,
            Self::New => NEW_FIELD,
            Self::Repeat => REPEAT_FIELD,
        }
    }
}

/// Where the dialog stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Editing,
    /// The engine encrypts the secrets again.
    Running,
    /// Changed: the note about the backups and Close.
    Done,
}

/// What the master password is asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    /// Changing it.
    Change,
    /// Switching on that the system's keychain opens the vault (RC-130-104, `system.rs`).
    SystemUnlock,
}

/// The open dialog.
#[derive(Debug)]
pub struct VaultPassword {
    pub purpose: Purpose,
    pub current: SecretString,
    pub new: SecretString,
    pub repeat: SecretString,
    /// Why the passwords were not sent, or the engine's refusal.
    pub problem: Option<String>,
    pub phase: Phase,
    /// Which opened dialog this is: an answer meant for one closed since is not this one's.
    number: u64,
    /// Opening through the system was on as the change was sent: a new master password ends it.
    system_was_on: bool,
}

impl VaultPassword {
    fn new(purpose: Purpose) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        Self {
            number: NEXT.fetch_add(1, Ordering::Relaxed),
            purpose,
            current: SecretString::from(""),
            new: SecretString::from(""),
            repeat: SecretString::from(""),
            problem: None,
            phase: Phase::Editing,
            system_was_on: false,
        }
    }

    /// Whether the dialog waits for the engine's answer to `purpose`.
    fn runs(&self, purpose: Purpose) -> bool {
        self.phase == Phase::Running && self.purpose == purpose
    }

    /// The engine's refusal under the fields, the current password typed again.
    fn refused(&mut self, code: &'static str) -> Vec<Effect> {
        self.phase = Phase::Editing;
        self.current = SecretString::from("");
        self.problem = Some(error_text(code));
        vec![focus(CURRENT_FIELD)]
    }

    /// The change the typed passwords ask for, or why it is not sent: the current one empty,
    /// the new one shorter than the engine's minimum, or unlike its repetition.
    pub fn change(&self) -> Result<Change, String> {
        if self.purpose == Purpose::SystemUnlock {
            return self.system_on();
        }
        let new = self.new.expose_secret();
        if self.current.expose_secret().is_empty() {
            return Err(t!("vault_password.current_empty").to_owned());
        }
        if new.chars().count() < MIN_MASTER_PASSWORD_LEN {
            return Err(error_text("master_password_too_short"));
        }
        if new != self.repeat.expose_secret() {
            return Err(t!("vault_password.mismatch").to_owned());
        }
        Ok(Change::Password {
            current: SecretParam::from(self.current.expose_secret()),
            new: SecretParam::from(new),
        })
    }
}

/// What the dialog's fields and buttons say, and the engine's answer.
#[derive(Debug, Clone)]
pub enum VaultPasswordMsg {
    /// The settings' Vault page and the palette's row: the dialog opens.
    Open,
    Input(Which, SecretString),
    /// Change, or Close once changed.
    Submit,
    Cancel,
    /// The engine's answer: the code of its refusal, if any.
    Changed(Result<(), &'static str>),
    /// The Vault page's checkbox for opening through the system (RC-130-104).
    SystemToggled(bool),
    /// It was switched on for the dialog of this number, or why not.
    SystemOn(u64, Result<(), &'static str>),
    /// It was switched off, or why not.
    SystemOff(Result<SystemUnlockOff, &'static str>),
    /// The one try through the system's keychain ended (`vault_ask/system.rs`).
    SystemOpened(SystemOpening),
}

fn wrap(message: VaultPasswordMsg) -> Message {
    Message::VaultPassword(message)
}

/// The dialog's work for the engine; its answer comes back to the dialog.
#[derive(Debug)]
pub enum Change {
    /// `vault.change_password`.
    Password {
        current: SecretParam,
        new: SecretParam,
    },
    /// Opening through the system switched on with the master password, or off, or tried: the
    /// engine's methods, which are no commands and so out of MCP's reach (RC-130-104).
    SystemOn(u64, SecretParam),
    SystemOff,
    Open(SystemAttempt),
}

impl Change {
    pub async fn run(self, engine: Engine) -> Message {
        let command = match self {
            Self::Password { current, new } => Command::ChangeMasterPassword { current, new },
            Self::SystemOn(dialog, password) => {
                return system::switch_on(&engine, dialog, password).await;
            }
            Self::SystemOff => return system::switch_off(&engine).await,
            Self::Open(attempt) => {
                return wrap(VaultPasswordMsg::SystemOpened(attempt.run().await));
            }
        };
        let result = engine
            .dispatch(command)
            .await
            .map(|_| ())
            .map_err(|error| error.code());
        wrap(VaultPasswordMsg::Changed(result))
    }
}

/// Whether a master password is set: only then is changing it offered.
pub fn master_password_set(engine: &Engine) -> bool {
    engine
        .vault()
        .is_some_and(|vault| vault.status().state != VaultStateKind::Absent)
}

fn focus(id: &'static str) -> Effect {
    Effect::Task(operation::focus(Id::new(id)))
}

impl App {
    /// A message of the dialog.
    pub(in crate::app) fn on_vault_password(&mut self, message: VaultPasswordMsg) -> Vec<Effect> {
        match message {
            VaultPasswordMsg::Open => {
                if !master_password_set(&self.engine) {
                    return Vec::new();
                }
                self.vault_password = Some(VaultPassword::new(Purpose::Change));
                vec![focus(CURRENT_FIELD)]
            }
            VaultPasswordMsg::Input(which, typed) => {
                if let Some(dialog) = self
                    .vault_password
                    .as_mut()
                    .filter(|dialog| dialog.phase == Phase::Editing)
                {
                    match which {
                        Which::Current => dialog.current = typed,
                        Which::New => dialog.new = typed,
                        Which::Repeat => dialog.repeat = typed,
                    }
                    dialog.problem = None;
                }
                Vec::new()
            }
            VaultPasswordMsg::Submit => self.submit_vault_password(),
            // A running change goes on; its result lands in the status line.
            VaultPasswordMsg::Cancel => {
                self.vault_password = None;
                Vec::new()
            }
            VaultPasswordMsg::Changed(result) => self.vault_password_changed(result),
            VaultPasswordMsg::SystemToggled(on) => self.system_unlock_toggled(on),
            VaultPasswordMsg::SystemOn(dialog, result) => {
                self.system_unlock_switched_on(dialog, result)
            }
            VaultPasswordMsg::SystemOff(result) => self.system_unlock_off(result),
            VaultPasswordMsg::SystemOpened(opening) => self.system_opened(opening),
        }
    }

    fn submit_vault_password(&mut self) -> Vec<Effect> {
        let system_on = self.engine.system_unlock_on();
        let Some(dialog) = self.vault_password.as_mut() else {
            return Vec::new();
        };
        match dialog.phase {
            Phase::Running => Vec::new(),
            Phase::Done => {
                self.vault_password = None;
                Vec::new()
            }
            Phase::Editing => match dialog.change() {
                Ok(change) => {
                    dialog.problem = None;
                    dialog.phase = Phase::Running;
                    dialog.system_was_on = system_on;
                    vec![Effect::VaultPassword(change)]
                }
                Err(problem) => {
                    dialog.problem = Some(problem);
                    Vec::new()
                }
            },
        }
    }

    /// The engine answered. Changed: the typed passwords go, the dialog shows the note about
    /// the backups. Refused: the reason under the fields, the current password typed again. A
    /// dialog closed meanwhile leaves the outcome to the status line.
    fn vault_password_changed(&mut self, result: Result<(), &'static str>) -> Vec<Effect> {
        let changed = || t!("vault_password.changed").to_owned();
        let Some(dialog) = self
            .vault_password
            .as_mut()
            .filter(|dialog| dialog.runs(Purpose::Change))
        else {
            self.info = Some(result.map_or_else(error_text, |()| changed()));
            return Vec::new();
        };
        match result {
            Ok(()) => {
                let system_was_on = dialog.system_was_on;
                *dialog = VaultPassword::new(Purpose::Change);
                dialog.phase = Phase::Done;
                dialog.system_was_on = system_was_on;
                self.info = Some(changed());
                if system_was_on {
                    self.show_system_unlock(SystemUnlockState::Off);
                }
                Vec::new()
            }
            Err(code) => dialog.refused(code),
        }
    }

    /// While the dialog is open it has every key and click: Tab walks its controls, Enter
    /// changes (or closes once changed), Escape cancels; `None` for any other message, or while
    /// it is closed.
    pub(super) fn vault_password_intercept(&mut self, message: &Message) -> Option<Vec<Effect>> {
        self.vault_password.as_ref()?;
        match message {
            Message::Key(chord) if field_walk::tab(chord).is_some() => field_walk::walk_key(chord),
            Message::Key(chord) | Message::KeyCaptured(chord) if *chord == escape() => {
                Some(self.on_vault_password(VaultPasswordMsg::Cancel))
            }
            // Enter with no control that took it; a field's own Enter submits.
            Message::Key(chord) if *chord == enter() => {
                Some(self.on_vault_password(VaultPasswordMsg::Submit))
            }
            Message::Key(_) | Message::KeyCaptured(_) | Message::Press => Some(Vec::new()),
            _ => None,
        }
    }

    /// The dialog's title, on its card and its window.
    pub(super) fn vault_password_title(&self) -> &'static str {
        match self.vault_password.as_ref().map(|dialog| dialog.purpose) {
            Some(Purpose::SystemUnlock) => t!("system_unlock.title"),
            _ => t!("vault_password.title"),
        }
    }

    /// The dialog over the window while it is open.
    pub(super) fn vault_password_layer(
        &self,
        tokens: &'static Tokens,
    ) -> Option<Element<'_, Message>> {
        Some(layout::dialog_card(
            Message::titled_head(self.vault_password_title()),
            self.vault_password_body(tokens)?,
            layout::SMALL_DIALOG_WIDTH,
            tokens,
        ))
    }

    /// The dialog's fields and buttons while it is open: on its card, or filling a window of its
    /// own.
    pub(super) fn vault_password_body(
        &self,
        tokens: &'static Tokens,
    ) -> Option<Element<'_, Message>> {
        let dialog = self.vault_password.as_ref()?;
        if dialog.phase == Phase::Done {
            let close = layout::primary_icon_button(
                Icon::Confirm,
                t!("vault_password.close"),
                Some(wrap(VaultPasswordMsg::Submit)),
            );
            let buttons = layout::button_row(Some(close), [], []);
            let mut body = column![fit::prose(t!("vault_password.done"))].spacing(10);
            if dialog.system_was_on {
                body = body.push(fit::prose(t!("system_unlock.password_changed")));
            }
            return Some(body.push(buttons).into());
        }
        let editing = dialog.phase == Phase::Editing;
        let system = dialog.purpose == Purpose::SystemUnlock;
        let mut body = if system {
            system::fields(dialog, tokens)
        } else {
            change_fields(dialog, tokens)
        };
        if let Some(problem) = &dialog.problem {
            body = body.push(fit::prose(problem.as_str()).color(tokens.status.danger));
        }
        if !editing {
            let running = if system {
                t!("system_unlock.running")
            } else {
                t!("vault_password.running")
            };
            body = body.push(fit::help_line(running, tokens));
        }
        let buttons = layout::button_row(
            Some(layout::primary_icon_button(
                Icon::Key,
                if system {
                    t!("system_unlock.ok")
                } else {
                    t!("vault_password.ok")
                },
                editing.then(|| wrap(VaultPasswordMsg::Submit)),
            )),
            [layout::secondary_icon_button(
                Icon::Close,
                t!("vault_password.cancel"),
                Some(wrap(VaultPasswordMsg::Cancel)),
            )],
            [],
        );
        Some(body.push(buttons).into())
    }
}

/// The change's text and its three fields.
fn change_fields<'a>(dialog: &'a VaultPassword, tokens: &'static Tokens) -> Column<'a, Message> {
    Column::new()
        .spacing(10)
        .push(fit::help_line(t!("vault_password.text"), tokens))
        .push(layout::captioned(
            t!("vault_password.current"),
            password_field(
                t!("vault_password.current"),
                Which::Current,
                &dialog.current,
            ),
        ))
        .push(layout::captioned(
            t!("vault_password.new"),
            password_field(t!("vault_password.new"), Which::New, &dialog.new),
        ))
        .push(layout::captioned(
            t!("vault_password.repeat"),
            password_field(t!("vault_password.repeat"), Which::Repeat, &dialog.repeat),
        ))
}

/// A masked field for one of the three passwords, under its caption `label`.
fn password_field<'a>(
    label: &str,
    which: Which,
    value: &'a SecretString,
) -> input::Field<'a, Message> {
    // field-label: each call stands in `layout::captioned` under its caption
    input::field(Marked::parse(label), value.expose_secret())
        .look(theme::cubes::field())
        .id(which.id())
        .secret()
        .on_input(move |typed| wrap(VaultPasswordMsg::Input(which, SecretString::from(typed))))
        .on_submit(wrap(VaultPasswordMsg::Submit))
}

/// The settings' Vault page's way in, under its rows: "Change master password..." while a
/// master password is set, and the checkbox for opening through the system; nothing without one.
pub fn settings_row<'a>(
    set: bool,
    system: SystemUnlockState,
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    if !set {
        return Column::new().into();
    }
    column![
        fit::label(t!("vault_password.settings_label")),
        fit::hint(t!("vault_password.settings_help"), tokens),
        layout::secondary_icon_button(
            Icon::Key,
            t!("vault_password.open"),
            Some(wrap(VaultPasswordMsg::Open)),
        ),
        system::settings_row(system, tokens),
    ]
    .spacing(6)
    .into()
}

#[cfg(test)]
#[path = "vault_password_tests.rs"]
mod tests;
