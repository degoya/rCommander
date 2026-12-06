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

use iced::{
    Element,
    widget::{Column, Id, column, operation, text_input},
};
use rc_engine::{Command, Engine, MIN_MASTER_PASSWORD_LEN, SecretParam, VaultStateKind};
use rc_vault::{ExposeSecret as _, SecretString};

use super::{
    App, Effect, Message,
    escape::{enter, escape},
    field_walk,
};
use crate::{
    i18n::{error_text, t},
    theme::{self, Tokens, fit, icon::Icon, layout},
};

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

/// The open dialog.
#[derive(Debug)]
pub struct VaultPassword {
    pub current: SecretString,
    pub new: SecretString,
    pub repeat: SecretString,
    /// Why the passwords were not sent, or the engine's refusal.
    pub problem: Option<String>,
    pub phase: Phase,
}

impl VaultPassword {
    fn new() -> Self {
        Self {
            current: SecretString::from(""),
            new: SecretString::from(""),
            repeat: SecretString::from(""),
            problem: None,
            phase: Phase::Editing,
        }
    }

    /// The change the typed passwords ask for, or why it is not sent: the current one empty,
    /// the new one shorter than the engine's minimum, or unlike its repetition.
    pub fn change(&self) -> Result<Change, String> {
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
        Ok(Change {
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
}

fn wrap(message: VaultPasswordMsg) -> Message {
    Message::VaultPassword(message)
}

/// `vault.change_password` for the engine; its answer comes back to the dialog.
#[derive(Debug)]
pub struct Change {
    current: SecretParam,
    new: SecretParam,
}

impl Change {
    pub async fn run(self, engine: Engine) -> Message {
        let command = Command::ChangeMasterPassword {
            current: self.current,
            new: self.new,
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
    pub(super) fn on_vault_password(&mut self, message: VaultPasswordMsg) -> Vec<Effect> {
        match message {
            VaultPasswordMsg::Open => {
                if !master_password_set(&self.engine) {
                    return Vec::new();
                }
                self.vault_password = Some(VaultPassword::new());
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
        }
    }

    fn submit_vault_password(&mut self) -> Vec<Effect> {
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
            .filter(|dialog| dialog.phase == Phase::Running)
        else {
            self.info = Some(result.map_or_else(error_text, |()| changed()));
            return Vec::new();
        };
        match result {
            Ok(()) => {
                *dialog = VaultPassword::new();
                dialog.phase = Phase::Done;
                self.info = Some(changed());
                Vec::new()
            }
            Err(code) => {
                dialog.phase = Phase::Editing;
                dialog.current = SecretString::from("");
                dialog.problem = Some(error_text(code));
                vec![focus(CURRENT_FIELD)]
            }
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

    /// The dialog over the window while it is open.
    pub(super) fn vault_password_layer(
        &self,
        tokens: &'static Tokens,
    ) -> Option<Element<'_, Message>> {
        Some(layout::dialog_card(
            Message::titled_head(t!("vault_password.title")),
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
            return Some(
                column![fit::prose(t!("vault_password.done")), buttons]
                    .spacing(10)
                    .into(),
            );
        }
        let editing = dialog.phase == Phase::Editing;
        let mut body = Column::new()
            .spacing(10)
            .push(fit::help_line(t!("vault_password.text"), tokens))
            .push(layout::captioned(
                t!("vault_password.current"),
                password_field(Which::Current, &dialog.current),
            ))
            .push(layout::captioned(
                t!("vault_password.new"),
                password_field(Which::New, &dialog.new),
            ))
            .push(layout::captioned(
                t!("vault_password.repeat"),
                password_field(Which::Repeat, &dialog.repeat),
            ));
        if let Some(problem) = &dialog.problem {
            body = body.push(fit::prose(problem.as_str()).color(tokens.status.danger));
        }
        if !editing {
            body = body.push(fit::help_line(t!("vault_password.running"), tokens));
        }
        let buttons = layout::button_row(
            Some(layout::primary_icon_button(
                Icon::Key,
                t!("vault_password.ok"),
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

/// A masked field for one of the three passwords.
fn password_field(which: Which, value: &SecretString) -> text_input::TextInput<'_, Message> {
    // field-label: each call stands in `layout::captioned` under its caption
    text_input("", value.expose_secret())
        .id(which.id())
        .secure(true)
        .style(theme::text_field)
        .font(theme::UI_FONT)
        .size(theme::TEXT_SIZE)
        .padding([5, 8])
        .on_input(move |typed| wrap(VaultPasswordMsg::Input(which, SecretString::from(typed))))
        .on_submit(wrap(VaultPasswordMsg::Submit))
}

/// The settings' Vault page's way in, under its rows: "Change master password..." while a
/// master password is set, nothing without one.
pub fn settings_row<'a>(set: bool, tokens: &'static Tokens) -> Element<'a, Message> {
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
    ]
    .spacing(6)
    .into()
}

#[cfg(test)]
#[path = "vault_password_tests.rs"]
mod tests;
