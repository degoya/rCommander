//! Proxies in the manager (RC-130-76): a new one from the tree's button, and its form saved in
//! one `proxies.save`. They are entries of their own, as shared credentials are
//! (`credentials.rs`); an SSH connection's form chooses one. Saving a password waits for an open
//! vault first.

use rc_engine::{Command, Outcome};

use super::{
    ConnectionManager, Focus, TreeItem,
    form::{Field, Form},
    jobs::Then,
    keys::focus_id,
    run,
};
use crate::{
    app::Effect,
    i18n::{error_text, t},
};

impl ConnectionManager {
    /// The button: an empty proxy's form.
    pub(super) fn new_proxy(&mut self) -> Vec<Effect> {
        self.plugin_form = None;
        self.form = Some(Form::new_proxy());
        self.pending = None;
        self.focus = Focus::Field(Field::Name);
        vec![focus_id(Field::Name.id())]
    }

    /// Saves a proxy's form; a password to store waits for an open vault.
    pub(super) fn save_proxy(&mut self) -> Vec<Effect> {
        let Some(plan) = self.checked(Form::proxy_plan) else {
            return Vec::new();
        };
        let secrets = plan.stores_secrets();
        self.send_save(secrets, run(Then::ProxySaved, Command::SaveProxy(plan)))
    }

    /// The saved proxy; one with a user and no password is saved, and the note says that it
    /// cannot be used yet.
    pub(super) fn proxy_saved(&mut self, result: Result<Outcome, &'static str>) -> Vec<Effect> {
        self.busy = false;
        match result {
            Ok(Outcome::Proxy { proxy }) => {
                if let Some(form) = &mut self.form {
                    form.saved();
                }
                self.tree.cursor = Some(TreeItem::Proxy(proxy.id));
                self.note = Some(if proxy.username.is_some() && !proxy.has_password {
                    (error_text("proxy_password_missing"), true)
                } else {
                    (t!("connections.saved").to_owned(), false)
                });
                vec![run(Then::Tree, Command::ListConnections)]
            }
            Ok(_) => Vec::new(),
            Err(code) => self.save_failed(code),
        }
    }
}

#[cfg(test)]
#[path = "proxies_tests.rs"]
mod tests;
