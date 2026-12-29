//! The form's messages and saving it in one command (`connections.save`): the fields, the
//! secrets - after the master-password prompt when the vault is not open - the login script, the
//! shared credential and the mark, all stored or none. A shared credential's form saves through
//! `credentials.rs`, a proxy's through `proxies.rs`.

use iced::Task;
use rc_engine::{Command, ConnectionId, Outcome, VaultStateKind};

use super::{
    ConnJob, ConnMsg, ConnectionManager, Focus, TreeItem,
    form::{Field, Form, secret_field},
    jobs::Then,
    run,
    source_access::SourceAccessMsg,
    vault::{AfterVault, Ask, VaultPrompt},
};
use crate::{
    app::{Effect, Message},
    i18n::{error_text, t},
};

impl ConnectionManager {
    /// A message of the form or of the master-password prompt.
    pub(super) fn form_message(&mut self, message: ConnMsg) -> Vec<Effect> {
        if let Some(effects) = self.prompt_message(&message) {
            return effects;
        }
        let Some(form) = self.form.as_mut() else {
            return Vec::new();
        };
        let field = match message {
            ConnMsg::Edit(edit) => form.edit(edit),
            ConnMsg::Secret(kind, value) => {
                form.secret(kind, value);
                secret_field(kind)
            }
            ConnMsg::Kind(kind) => {
                form.set_kind(kind);
                Field::Kind
            }
            ConnMsg::Auth(auth) => {
                form.set_auth(auth);
                Field::Auth
            }
            ConnMsg::View(view) => {
                form.set_view(view);
                Field::View
            }
            ConnMsg::Script(script) => {
                form.set_script(script);
                Field::Script
            }
            ConnMsg::ThemeLight(theme) => {
                form.set_theme(false, theme);
                Field::ThemeLight
            }
            ConnMsg::ThemeDark(theme) => {
                form.set_theme(true, theme);
                Field::ThemeDark
            }
            ConnMsg::Shared(shared) => {
                form.set_shared(shared);
                Field::Credential
            }
            ConnMsg::Jump(jump) => {
                form.set_jump(jump);
                Field::Jump
            }
            ConnMsg::Proxy(proxy) => {
                form.set_proxy(proxy);
                Field::Proxy
            }
            ConnMsg::ProxyKind(kind) => {
                form.set_proxy_kind(kind);
                Field::ProxyKind
            }
            ConnMsg::Toggle(field) => {
                form.toggle(field);
                field
            }
            ConnMsg::Reveal(reveal) => {
                // Typed secrets show in clear only while the vault is not locked.
                form.reveal = reveal && self.vault != Some(VaultStateKind::Locked);
                return Vec::new();
            }
            ConnMsg::Save => return self.save_only(),
            ConnMsg::SaveOpen => {
                self.open_saved = true;
                return self.save();
            }
            _ => return Vec::new(),
        };
        self.focus = Focus::Field(field);
        Vec::new()
    }

    /// Saves the form and stays, whatever an earlier "Save and open" that stored nothing asked.
    pub(super) fn save_only(&mut self) -> Vec<Effect> {
        self.open_saved = false;
        self.save()
    }

    /// Saves the form: invalid fields stop it at the field; secrets wait for an open vault.
    pub(super) fn save(&mut self) -> Vec<Effect> {
        if self.busy {
            return Vec::new();
        }
        if self.plugin_form.is_some() {
            return self.save_plugin_connection();
        }
        if self.form.as_ref().is_some_and(Form::is_credential) {
            return self.save_credential();
        }
        if self.form.as_ref().is_some_and(Form::is_proxy) {
            return self.save_proxy();
        }
        let Some(plan) = self.checked(Form::plan) else {
            return Vec::new();
        };
        let secrets = plan.stores_secrets();
        let root = self.form.as_ref().and_then(Form::root_change);
        self.send_save(
            secrets,
            Effect::Connections(ConnJob::Save(Box::new(plan), root)),
        )
    }

    /// The plan of the form, the connection's or the credential's: its fields' errors cleared;
    /// `None` without a form or with the fields that stop it marked and the note why.
    pub(super) fn checked<P>(
        &mut self,
        plan: impl FnOnce(&Form) -> Result<P, Vec<(Field, &'static str)>>,
    ) -> Option<P> {
        let form = self.form.as_mut()?;
        match plan(&*form) {
            Ok(plan) => {
                form.errors.clear();
                Some(plan)
            }
            Err(invalid) => {
                form.errors = invalid
                    .into_iter()
                    .map(|(field, code)| (field, error_text(code)))
                    .collect();
                form.show_errors();
                self.note = Some((t!("connections.invalid").to_owned(), true));
                None
            }
        }
    }

    /// Sends the checked form's `save`; one that stores `secrets` waits for an open vault first.
    pub(super) fn send_save(&mut self, secrets: bool, save: Effect) -> Vec<Effect> {
        if secrets && let Some(ask) = self.vault.and_then(Ask::for_state) {
            return self.ask_vault(ask, AfterVault::Save);
        }
        self.busy = true;
        self.note = None;
        vec![save]
    }

    pub(super) fn saved(&mut self, result: Result<ConnectionId, &'static str>) -> Vec<Effect> {
        self.busy = false;
        match result {
            Ok(id) => {
                let unmet = self.unmet_need();
                let opens = std::mem::take(&mut self.open_saved);
                if let Some(form) = &mut self.form {
                    form.saved();
                }
                self.tree.cursor = Some(TreeItem::Connection(id));
                self.root = super::root_files::StoredRoot::default();
                self.note = Some(match unmet {
                    Some(why) => (why.to_owned(), true),
                    None => (t!("connections.saved").to_owned(), false),
                });
                // The tree's events bring the stored state; read it in any case.
                let mut effects = vec![run(Then::Tree, Command::ListConnections)];
                if opens && let Some(form) = &self.form {
                    let open =
                        Message::Connections(super::remote::opened(id, form.kind, form.view));
                    effects.push(Effect::Task(Task::done(open)));
                }
                effects
            }
            Err(code) => self.save_failed(code),
        }
    }

    /// A refused save: nothing was stored, the message stands at its field.
    pub(super) fn save_failed(&mut self, code: &'static str) -> Vec<Effect> {
        if let Some(ask) = Ask::for_code(code) {
            self.vault = Some(ask.state());
            return self.ask_vault(ask, AfterVault::Save);
        }
        let text = error_text(code);
        if let Some(form) = &mut self.plugin_form {
            self.note = Some(form.refused(code, text));
            return Vec::new();
        }
        let field = self.form.as_ref().and_then(|form| form.field_of(code));
        match (field, self.form.as_mut()) {
            (Some(field), Some(form)) => {
                form.errors.retain(|(at, _)| *at != field);
                form.errors.push((field, text));
                form.show_errors();
                self.note = Some((t!("connections.invalid").to_owned(), true));
            }
            _ => self.note = Some((text, true)),
        }
        Vec::new()
    }

    /// Opens the master-password prompt; `after` runs once the vault is open.
    pub(super) fn ask_vault(&mut self, ask: Ask, after: AfterVault) -> Vec<Effect> {
        self.prompt = Some(VaultPrompt::new(ask, after));
        self.focus = Focus::Tree;
        vec![super::keys::focus_id(super::view::VAULT_FIELD)]
    }

    /// The prompt's own messages; `None` for the form's.
    fn prompt_message(&mut self, message: &ConnMsg) -> Option<Vec<Effect>> {
        match message {
            ConnMsg::VaultInput(repeat, value) => {
                if let Some(prompt) = self.prompt.as_mut().filter(|prompt| !prompt.busy) {
                    if *repeat {
                        prompt.repeat = value.clone();
                    } else {
                        prompt.password = value.clone();
                    }
                    prompt.error = None;
                }
                Some(Vec::new())
            }
            ConnMsg::VaultSubmit => {
                let Some(prompt) = self.prompt.as_mut().filter(|prompt| !prompt.busy) else {
                    return Some(Vec::new());
                };
                Some(match prompt.command() {
                    Ok(command) => {
                        prompt.busy = true;
                        vec![run(Then::VaultOpened, command)]
                    }
                    Err(text) => {
                        prompt.error = Some(text.to_owned());
                        Vec::new()
                    }
                })
            }
            ConnMsg::VaultCancel => {
                self.prompt = None;
                self.key_setup_waits();
                self.close = self.prompt_only;
                Some(Vec::new())
            }
            _ => None,
        }
    }

    /// The vault opened, or the password was refused.
    pub(super) fn vault_opened(&mut self, result: Result<Outcome, &'static str>) -> Vec<Effect> {
        let Some(prompt) = self.prompt.as_mut() else {
            return Vec::new();
        };
        prompt.busy = false;
        match result {
            Ok(outcome) => {
                self.vault = Some(match outcome {
                    Outcome::Vault(status) => status.state,
                    _ => VaultStateKind::Unlocked,
                });
                let after = prompt.after.clone();
                self.prompt = None;
                match after {
                    AfterVault::Save => self.save(),
                    AfterVault::SourceAccess => self.on_source_access(SourceAccessMsg::Save),
                    AfterVault::TakeKeys(keys) => {
                        vec![Effect::Connections(ConnJob::TakeKeys(keys))]
                    }
                    AfterVault::TcPasswords(command) => {
                        vec![run(Then::TcPasswords, *command)]
                    }
                    AfterVault::Nothing => {
                        self.close = self.prompt_only;
                        self.note = Some((t!("connections.vault.unlocked").to_owned(), false));
                        Vec::new()
                    }
                    // The connection or transfer the locked vault refused runs again, once.
                    AfterVault::Retry(retry) => {
                        self.close = self.prompt_only;
                        self.note = Some((t!("connections.vault.unlocked").to_owned(), false));
                        vec![retry.effect()]
                    }
                }
            }
            Err(code) => {
                // Created meanwhile, elsewhere: it is unlocked instead.
                if code == "vault_exists" {
                    prompt.ask = Ask::Unlock;
                }
                prompt.error = Some(error_text(code));
                Vec::new()
            }
        }
    }
}

#[cfg(test)]
#[path = "save_tests.rs"]
mod tests;
