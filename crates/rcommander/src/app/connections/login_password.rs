//! The question for the password a connection's login script sends and that is not stored
//! (RC-120-76): asked when the connection opens, in the window, with "Store in the vault", in
//! place of the form or alone in the small dialog the unlock prompt uses. The answer goes to
//! `secrets.provide_password`, then the refused commands run again. Escape runs nothing.

use rc_engine::{Command, ConnectionId, PanelId, ProvidePasswordRequest, SecretParam};
use rc_vault::{ExposeSecret as _, SecretString};

use super::{
    ConnectionManager,
    vault::{AfterVault, Ask, Retry},
};
use crate::{
    app::{App, Effect},
    i18n::{error_text, t},
};

/// The open question.
#[derive(Debug, Clone)]
pub struct LoginPassword {
    pub connection: ConnectionId,
    /// The connection's name, for the question's text.
    pub name: String,
    pub password: SecretString,
    /// Keep it in the vault; else it serves this shell only.
    pub store: bool,
    pub error: Option<String>,
    /// The panel and the commands the missing password refused, run again with the answer.
    panel: PanelId,
    commands: Vec<Command>,
}

/// What the question's controls and the refused jobs say.
#[derive(Debug, Clone)]
pub enum LoginPasswordMsg {
    /// A window job needs the password of `connection`.
    Needed {
        connection: ConnectionId,
        name: String,
        panel: PanelId,
        commands: Vec<Command>,
    },
    /// A password to store and no vault yet: the master password is made first.
    NoVault(PanelId, Vec<Command>),
    Input(SecretString),
    Store(bool),
    Submit,
    Cancel,
}

impl App {
    /// A window job that needs the password, or the vault to keep it: asked in the open manager
    /// or alone. One an open question cannot take is the panel's error, as any failed job.
    pub(super) fn login_password_needed(&mut self, message: LoginPasswordMsg) -> Vec<Effect> {
        let (panel, code) = match &message {
            LoginPasswordMsg::Needed { panel, .. } => (*panel, "login_password_needed"),
            LoginPasswordMsg::NoVault(panel, _) => (*panel, "vault_absent"),
            _ => return Vec::new(),
        };
        let manager = self.vault_prompt_host();
        if manager.asks() {
            self.pane_mut(panel).error = Some(error_text(code));
            return Vec::new();
        }
        match message {
            LoginPasswordMsg::Needed {
                connection,
                name,
                panel,
                commands,
            } => {
                manager.login_password = Some(LoginPassword {
                    connection,
                    name,
                    password: SecretString::from(""),
                    store: false,
                    error: None,
                    panel,
                    commands,
                });
                vec![super::keys::focus_id(super::view::VAULT_FIELD)]
            }
            LoginPasswordMsg::NoVault(panel, commands) => {
                manager.ask_vault(Ask::Create, AfterVault::Retry(Retry::Job(panel, commands)))
            }
            _ => Vec::new(),
        }
    }
}

impl ConnectionManager {
    /// Whether a question stands in place of the form: the master password's, this one or the
    /// key sign-in's.
    pub fn asks(&self) -> bool {
        self.prompt.is_some() || self.login_password.is_some() || self.key_setup.is_some()
    }

    /// A control of the question.
    pub(super) fn on_login_password(&mut self, message: LoginPasswordMsg) -> Vec<Effect> {
        let Some(asked) = self.login_password.as_mut() else {
            return Vec::new();
        };
        match message {
            LoginPasswordMsg::Input(value) => {
                asked.password = value;
                asked.error = None;
            }
            LoginPasswordMsg::Store(store) => asked.store = store,
            LoginPasswordMsg::Submit => {
                let typed = asked.password.expose_secret();
                if typed.trim().is_empty() {
                    asked.error = Some(t!("connections.login_password.empty").to_owned());
                    return Vec::new();
                }
                let provide = Command::ProvidePassword(ProvidePasswordRequest {
                    connection_id: asked.connection,
                    password: SecretParam::from(typed),
                    store: asked.store,
                });
                let commands = std::iter::once(provide)
                    .chain(std::mem::take(&mut asked.commands))
                    .collect();
                let panel = asked.panel;
                self.drop_login_password();
                return vec![Effect::Dispatch(panel, commands)];
            }
            LoginPasswordMsg::Cancel => self.drop_login_password(),
            LoginPasswordMsg::Needed { .. } | LoginPasswordMsg::NoVault(..) => {}
        }
        Vec::new()
    }

    /// Takes the question away, and the window that was opened for it alone.
    pub(super) fn drop_login_password(&mut self) {
        self.login_password = None;
        self.close = self.prompt_only;
    }
}

#[cfg(test)]
#[path = "login_password_tests.rs"]
mod tests;
