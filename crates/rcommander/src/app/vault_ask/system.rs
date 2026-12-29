//! The one try to open the vault through the system's keychain (RC-130-104), before the master
//! password is asked for: wherever a dialog has just opened its unlock question - the connection
//! manager's prompt, a login script's secrets, Quick Connect, an export or import - that question
//! waits for the keychain's answer. Opened, it is answered as if the password had been typed;
//! refused, it is an ordinary question again. A question no command of the window waits for - a tunnel's
//! first connection asks one - never takes the try. The engine hands the try out once
//! ([`rc_engine::Engine::system_attempt`]), so every later question is the master password's.

use rc_engine::{SystemOpening, VaultStateKind};

use super::Ask;
use crate::{
    app::{
        App, Effect, connections, database_dialog, login_scripts, quick_connect, vault_password,
    },
    i18n::t,
};

impl App {
    /// After each message: a question for the master password that has just opened waits for the
    /// keychain when the one try is still there.
    pub(in crate::app) fn try_system_unlock(&mut self) -> Vec<Effect> {
        if !self.waits_for_system() {
            self.engine.drop_system_attempt();
        }
        let asks = self.unlock_prompts().next().is_some()
            || self
                .quick
                .as_ref()
                .is_some_and(quick_connect::QuickDialog::asks_unlock)
            || self
                .database
                .as_ref()
                .is_some_and(database_dialog::DatabaseDialog::asks_unlock);
        if !asks {
            return Vec::new();
        }
        let Some(attempt) = self.engine.system_attempt() else {
            return Vec::new();
        };
        for prompt in self.unlock_prompts() {
            prompt.busy = true;
        }
        if let Some(dialog) = self.quick.as_mut().filter(|dialog| dialog.asks_unlock()) {
            dialog.wait_for_system(true);
        }
        if let Some(dialog) = self.database.as_mut().filter(|dialog| dialog.asks_unlock()) {
            dialog.wait_for_system(true);
        }
        self.info = Some(t!("system_unlock.asking").to_owned());
        vec![Effect::VaultPassword(vault_password::Change::Open(attempt))]
    }

    /// Whether a question still waits for the keychain's answer; none does once it was cancelled.
    fn waits_for_system(&self) -> bool {
        let busy = |prompt: Option<&connections::VaultPrompt>| {
            unlocks(prompt) && prompt.is_some_and(|prompt| prompt.busy)
        };
        self.connections
            .as_ref()
            .is_some_and(|manager| busy(manager.prompt.as_ref()))
            || self
                .login_scripts
                .as_ref()
                .is_some_and(|editor| busy(editor.vault.as_ref()))
            || self
                .quick
                .as_ref()
                .is_some_and(quick_connect::QuickDialog::waits_for_system)
            || self
                .database
                .as_ref()
                .is_some_and(database_dialog::DatabaseDialog::waits_for_system)
    }

    /// The prompts for the master password of an existing vault that nothing answers yet.
    fn unlock_prompts(&mut self) -> impl Iterator<Item = &mut connections::VaultPrompt> {
        // The manager's question may come from a tunnel somebody connected to, with nobody at the
        // window: only one a refused command of the window waits for takes the try.
        let manager = self
            .connections
            .as_mut()
            .and_then(|manager| manager.prompt.as_mut())
            .filter(|prompt| prompt.after != connections::AfterVault::Nothing);
        let script = self
            .login_scripts
            .as_mut()
            .and_then(|editor| editor.vault.as_mut());
        manager
            .into_iter()
            .chain(script)
            .filter(|prompt| prompt.ask == Ask::Unlock && !prompt.busy)
    }

    /// The keychain answered.
    pub(in crate::app) fn system_opened(&mut self, opening: SystemOpening) -> Vec<Effect> {
        self.info = match opening {
            SystemOpening::Opened => Some(t!("connections.vault.unlocked").to_owned()),
            // Cancelled meanwhile: nothing asks for the master password.
            SystemOpening::Refused if !self.waits_for_system() => None,
            SystemOpening::Refused => Some(t!("system_unlock.refused").to_owned()),
            SystemOpening::SwitchedOff => Some(t!("system_unlock.switched_off").to_owned()),
        };
        if opening == SystemOpening::SwitchedOff {
            self.show_system_unlock(rc_engine::SystemUnlockState::Off);
        }
        let opened = opening == SystemOpening::Opened;
        let status = self
            .engine
            .vault()
            .filter(|_| opened)
            .map(|vault| vault.status());
        let mut effects = Vec::new();
        if let Some(manager) = self
            .connections
            .as_mut()
            .filter(|manager| unlocks(manager.prompt.as_ref()))
        {
            effects.extend(manager.keychain_answered(status));
            effects.extend(self.close_connections_if_asked());
        }
        if self
            .login_scripts
            .as_ref()
            .is_some_and(|editor| unlocks(editor.vault.as_ref()))
        {
            effects.extend(self.script_vault_opened(opened));
        }
        if let Some(dialog) = self
            .quick
            .as_mut()
            .filter(|dialog| dialog.waits_for_system())
        {
            dialog.wait_for_system(false);
            if opened {
                dialog.vault = None;
                effects.extend(self.on_quick_connect(quick_connect::QuickMsg::Confirm));
            }
        }
        if let Some(dialog) = self
            .database
            .as_mut()
            .filter(|dialog| dialog.waits_for_system())
        {
            dialog.wait_for_system(false);
            if opened {
                dialog.exchange.vault = None;
                effects.extend(self.on_database(database_dialog::DatabaseMsg::Confirm));
            }
        }
        effects
    }
}

/// Whether `prompt` asks for the master password of an existing vault.
fn unlocks(prompt: Option<&connections::VaultPrompt>) -> bool {
    prompt.is_some_and(|prompt| prompt.ask == Ask::Unlock)
}

impl quick_connect::QuickDialog {
    /// Whether the dialog asks for the master password of an existing vault.
    fn asks_unlock(&self) -> bool {
        self.vault == Some(VaultStateKind::Locked)
            && !self.system
            && self.phase != quick_connect::QuickPhase::Connecting
    }

    fn waits_for_system(&self) -> bool {
        self.system
    }

    fn wait_for_system(&mut self, waits: bool) {
        self.system = waits;
        self.phase = if waits {
            quick_connect::QuickPhase::Connecting
        } else {
            quick_connect::QuickPhase::Editing
        };
    }
}

impl database_dialog::DatabaseDialog {
    /// Whether an export or import asks for the master password of an existing vault.
    fn asks_unlock(&self) -> bool {
        self.exchange.vault == Some(Ask::Unlock)
            && !self.system
            && self.phase != database_dialog::Phase::Running
    }

    fn waits_for_system(&self) -> bool {
        self.system
    }

    fn wait_for_system(&mut self, waits: bool) {
        self.system = waits;
        self.phase = if waits {
            database_dialog::Phase::Running
        } else {
            database_dialog::Phase::Editing
        };
    }
}

impl App {
    fn script_vault_opened(&mut self, opened: bool) -> Vec<Effect> {
        if opened {
            let message = login_scripts::VaultMsg::Opened(Ok(()));
            return self.on_login_scripts(login_scripts::Message::Vault(message));
        }
        if let Some(prompt) = self
            .login_scripts
            .as_mut()
            .and_then(|editor| editor.vault.as_mut())
        {
            prompt.busy = false;
        }
        Vec::new()
    }
}

#[cfg(test)]
#[path = "system_tests.rs"]
mod tests;
