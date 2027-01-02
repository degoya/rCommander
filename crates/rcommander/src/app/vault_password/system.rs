//! Opening the vault through the system's keychain switched on and off (RC-130-104): a checkbox on
//! the settings' Vault page. On asks first, in the master password's dialog - what it gives away in
//! plain words, and the master password itself, so nobody switches it on at an open window in
//! passing. Off is done at once.

use iced::{Element, widget::Column};
use rc_engine::{Engine, SecretParam, SystemUnlockOff, SystemUnlockState};
use rc_vault::ExposeSecret as _;

use super::{Change, Purpose, VaultPassword, VaultPasswordMsg, Which, password_field, wrap};
use crate::{
    app::{App, Effect, Message},
    i18n::{error_text, t},
    theme::{Tokens, fit, layout},
};

impl VaultPassword {
    /// The master password to switch it on with, or why it is not sent.
    pub(super) fn system_on(&self) -> Result<Change, String> {
        let typed = self.current.expose_secret();
        if typed.is_empty() {
            return Err(t!("connections.vault.empty").to_owned());
        }
        Ok(Change::SystemOn(self.number, SecretParam::from(typed)))
    }
}

/// Switches it on or off in `engine`.
pub(super) async fn switch_on(engine: &Engine, dialog: u64, password: SecretParam) -> Message {
    let result = engine
        .switch_system_unlock_on(&password)
        .await
        .map_err(|error| error.code());
    wrap(VaultPasswordMsg::SystemOn(dialog, result))
}

pub(super) async fn switch_off(engine: &Engine) -> Message {
    let result = engine
        .switch_system_unlock_off()
        .await
        .map_err(|error| error.code());
    wrap(VaultPasswordMsg::SystemOff(result))
}

impl App {
    /// The checkbox.
    pub(super) fn system_unlock_toggled(&mut self, on: bool) -> Vec<Effect> {
        if !on {
            return vec![Effect::VaultPassword(Change::SystemOff)];
        }
        if !super::master_password_set(&self.engine) {
            return Vec::new();
        }
        self.vault_password = Some(VaultPassword::new(Purpose::SystemUnlock));
        vec![super::focus(super::CURRENT_FIELD)]
    }

    /// The engine switched it on, or refused. A dialog cancelled meanwhile meant no: what was switched
    /// on is switched off again.
    pub(super) fn system_unlock_switched_on(
        &mut self,
        number: u64,
        result: Result<(), &'static str>,
    ) -> Vec<Effect> {
        let Some(dialog) = self
            .vault_password
            .as_mut()
            .filter(|dialog| dialog.number == number && dialog.runs(Purpose::SystemUnlock))
        else {
            return match result {
                Ok(()) => vec![Effect::VaultPassword(Change::SystemOff)],
                Err(_) => Vec::new(),
            };
        };
        if let Err(code) = result {
            return dialog.refused(code);
        }
        self.vault_password = None;
        // A dialog cancelled before this one may have switched it off again meanwhile.
        let (text, state) = if self.engine.system_unlock_on() {
            (t!("system_unlock.on_done"), SystemUnlockState::On)
        } else {
            (t!("system_unlock.off_done"), SystemUnlockState::Off)
        };
        self.info = Some(text.to_owned());
        self.show_system_unlock(state);
        Vec::new()
    }

    pub(super) fn system_unlock_off(
        &mut self,
        result: Result<SystemUnlockOff, &'static str>,
    ) -> Vec<Effect> {
        self.info = Some(match result {
            Ok(SystemUnlockOff::Clean) => t!("system_unlock.off_done").to_owned(),
            Ok(SystemUnlockOff::EntryLeft) => t!("system_unlock.off_entry_left").to_owned(),
            Err(code) => error_text(code),
        });
        if result.is_ok() && !self.engine.system_unlock_on() {
            self.show_system_unlock(SystemUnlockState::Off);
        }
        Vec::new()
    }

    /// The open settings show `state`.
    pub(in crate::app) fn show_system_unlock(&mut self, state: SystemUnlockState) {
        if let Some(settings) = &mut self.settings {
            settings.show_system_unlock(state);
        }
    }
}

/// The dialog's text and field: the warning, then the master password.
pub(super) fn fields<'a>(
    dialog: &'a VaultPassword,
    tokens: &'static Tokens,
) -> Column<'a, Message> {
    Column::new()
        .spacing(10)
        .push(fit::prose(t!("system_unlock.warning")).color(tokens.text))
        .push(layout::captioned(
            t!("connections.vault.password"),
            password_field(
                t!("connections.vault.password"),
                Which::Current,
                &dialog.current,
            ),
        ))
}

/// The Vault page's checkbox with its line; greyed out with the reason where the system has no
/// keychain.
pub(super) fn settings_row<'a>(
    state: SystemUnlockState,
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    let there = state != SystemUnlockState::Unavailable;
    let help = if there {
        t!("system_unlock.help")
    } else {
        t!("error.keychain_unavailable")
    };
    Column::new()
        .spacing(6)
        .push(layout::check(
            t!("system_unlock.switch"),
            state == SystemUnlockState::On,
            there,
            |on| wrap(VaultPasswordMsg::SystemToggled(on)),
        ))
        .push(fit::hint(help, tokens))
        .into()
}
