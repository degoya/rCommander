//! The master-password prompt under a script's secrets (RC-130-38): a secret the engine refuses
//! because the vault is locked or not made yet stays typed, the prompt opens below it, and once
//! the vault is open the secret is stored. The prompt itself is the connection manager's
//! ([`VaultPrompt`]); here it stands beside the script instead of over it.

use iced::{
    Element,
    widget::{column, row},
};
use rc_engine::Command;
use rc_vault::{ExposeSecret as _, SecretString};
use rcubes::{focus::Marked, input};

use super::{Action, Editor, Message};
use crate::{
    app::{
        connections::{AfterVault, VaultPrompt},
        vault_ask::Ask,
    },
    i18n::{error_text, t},
    theme::{
        self, Tokens,
        fit::{help_line, prose},
        icon::Icon,
        layout,
    },
};

/// The master password's field, which takes the keyboard as the prompt opens.
pub(super) const MASTER_FIELD: &str = "rcommander.login_scripts.master";

/// What the prompt's controls and the engine's answer say.
#[derive(Debug, Clone)]
pub(crate) enum VaultMsg {
    Master(SecretString),
    Repeat(SecretString),
    Submit,
    Cancel,
    /// The vault opened, or why not.
    Opened(Result<(), &'static str>),
}

impl Editor {
    /// The secret could not be stored: a vault that is not open asks for the master password,
    /// any other refusal is shown.
    pub(super) fn secret_refused(&mut self, code: &'static str) {
        match Ask::for_code(code) {
            Some(ask) => {
                self.error = None;
                self.vault = Some(VaultPrompt::new(ask, AfterVault::Nothing));
            }
            None => self.error = Some(code.to_owned()),
        }
    }

    pub(super) fn vault_message(&mut self, message: VaultMsg) -> Action {
        let Some(prompt) = self.vault.as_mut() else {
            return Action::None;
        };
        match message {
            VaultMsg::Opened(Ok(())) => {
                self.vault = None;
                return self.store_secret();
            }
            VaultMsg::Opened(Err(code)) => {
                prompt.busy = false;
                // Created meanwhile, elsewhere: it is unlocked instead.
                if code == "vault_exists" {
                    prompt.ask = Ask::Unlock;
                }
                prompt.error = Some(error_text(code));
            }
            VaultMsg::Cancel => self.vault = None,
            _ if prompt.busy => {}
            VaultMsg::Master(value) => {
                prompt.password = value;
                prompt.error = None;
            }
            VaultMsg::Repeat(value) => {
                prompt.repeat = value;
                prompt.error = None;
            }
            VaultMsg::Submit => match prompt.command() {
                Ok(command) => {
                    prompt.busy = true;
                    return Action::Dispatch(command);
                }
                Err(text) => prompt.error = Some(text.to_owned()),
            },
        }
        Action::None
    }

    /// The prompt under the secrets, while it is open.
    pub(super) fn vault_prompt(&self, tokens: &'static Tokens) -> Option<Element<'_, Message>> {
        let prompt = self.vault.as_ref()?;
        let create = prompt.ask == Ask::Create;
        let help = if create {
            t!("connections.vault.create_help")
        } else {
            t!("connections.vault.unlock_help")
        };
        let mut body = column![
            help_line(help, tokens),
            layout::captioned(
                t!("connections.vault.password"),
                input::field(
                    Marked::parse(t!("connections.vault.password")),
                    prompt.password.expose_secret()
                )
                .look(theme::cubes::window_field())
                .id(MASTER_FIELD)
                .secret()
                .on_input(|value| Message::Vault(VaultMsg::Master(value.into())))
                .on_submit(Message::Vault(VaultMsg::Submit)),
            ),
        ]
        .spacing(8);
        if create {
            body = body.push(layout::captioned(
                t!("connections.vault.repeat"),
                input::field(
                    Marked::parse(t!("connections.vault.repeat")),
                    prompt.repeat.expose_secret(),
                )
                .look(theme::cubes::window_field())
                .secret()
                .on_input(|value| Message::Vault(VaultMsg::Repeat(value.into())))
                .on_submit(Message::Vault(VaultMsg::Submit)),
            ));
        }
        if let Some(error) = &prompt.error {
            body = body.push(prose(error.as_str()).color(tokens.status.danger));
        }
        let buttons = row![
            layout::secondary_icon_button(
                Icon::Confirm,
                t!("connections.vault.ok"),
                (!prompt.busy).then_some(Message::Vault(VaultMsg::Submit)),
            ),
            layout::secondary_icon_button(
                Icon::Close,
                t!("connections.vault.cancel"),
                Some(Message::Vault(VaultMsg::Cancel)),
            ),
        ]
        .spacing(8);
        Some(body.push(buttons).into())
    }
}

/// Whether `command` opens the vault for the prompt.
pub(super) fn opens(command: &Command) -> bool {
    matches!(
        command,
        Command::CreateVault { .. } | Command::UnlockVault { .. }
    )
}
