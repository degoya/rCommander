//! The form follows the tree: the connection, shared credential or proxy under the cursor, as stored
//! now, unless the form has edits; a plugin's connection has a form of its own
//! (`plugin_connection.rs`).

use rc_engine::SecretKind;

use super::{ConnectionManager, TreeItem, form::Form};

impl ConnectionManager {
    /// A form without edits shows what is under the cursor as stored now; one with edits keeps
    /// them and is measured against it.
    pub(super) fn refresh_form(&mut self) {
        if self.refresh_plugin_form() {
            self.form = None;
            return;
        }
        let dirty = self.form.as_ref().is_some_and(|form| form.dirty);
        if dirty {
            self.rebase_form();
            self.fit_form();
            return;
        }
        let shown = match self.tree.current() {
            Some(TreeItem::Connection(id)) => self
                .tree
                .connection(id)
                .map(|connection| Form::of(connection, self.is_favourite(id))),
            Some(TreeItem::Credential(id)) => self.tree.credential(id).map(Form::of_credential),
            Some(TreeItem::Proxy(id)) => self.tree.proxy(id).map(Form::of_proxy),
            _ => None,
        };
        let new_form = self.form.as_ref().is_some_and(|form| !form.is_stored());
        self.form = match shown {
            Some(form) => Some(form),
            // A new connection's, credential's or proxy's form stays while the cursor is on a
            // folder.
            None if new_form => self.form.take(),
            None => None,
        };
        self.fit_form();
    }

    /// The cursor moved to `item`: the form shows it, its edits gone.
    pub(super) fn show(&mut self, item: Option<TreeItem>) {
        if let Some(form) = &mut self.form {
            form.dirty = false;
        }
        self.plugin_form = None;
        if !matches!(
            item,
            Some(TreeItem::Connection(_) | TreeItem::Credential(_) | TreeItem::Proxy(_))
        ) {
            self.form = None;
        }
        self.refresh_form();
    }

    /// The form knows which secrets its login script sends (RC-120-76), and the name a new
    /// connection gets without one typed (RC-130-102).
    pub(super) fn needs_follow(&mut self) {
        if let Some(form) = &mut self.form {
            let folder = form.folder;
            let beside = self.tree.tree.connections.iter();
            let beside = beside.filter(|connection| connection.folder_id == folder);
            form.suggest_name(beside.map(|connection| connection.name.as_str()));
            form.needs = form
                .script
                .and_then(|script| self.script_needs.get(&script).copied())
                .unwrap_or_default();
        }
    }

    /// Why the form's login script will stop on the connection as saved now, if it will: a
    /// secret it sends is stored neither with the connection, its shared credential nor the
    /// script, and no secret source has it.
    pub(super) fn unmet_need(&self) -> Option<&'static str> {
        let form = self.form.as_ref()?;
        let mut stored = form.stored_after_save();
        if let Some(shared) = form.shared {
            stored.has_password = self
                .tree
                .credential(shared)
                .is_some_and(|credential| credential.secrets.has_password);
        } else if form.id().is_some() && self.sources.connection == form.id() {
            stored.has_password |= self.sources.mapping(SecretKind::Password).is_some();
        }
        if form.id().is_some() && self.sources.connection == form.id() {
            stored.has_totp_seed |= self.sources.mapping(SecretKind::TotpSeed).is_some();
        }
        form.needs.unmet(stored)
    }

    /// A form with edits measured against what is stored now.
    fn rebase_form(&mut self) {
        let Some(form) = self.form.as_ref() else {
            return;
        };
        let (connection, credential, proxy) = (form.id(), form.credential_id(), form.proxy_id());
        if let Some(id) = connection
            && let Some(connection) = self.tree.connection(id).cloned()
        {
            let favourite = self.is_favourite(id);
            if let Some(form) = &mut self.form {
                form.rebase(&connection, favourite);
            }
        } else if let Some(id) = credential
            && let Some(credential) = self.tree.credential(id).cloned()
            && let Some(form) = &mut self.form
        {
            form.rebase_credential(&credential);
        } else if let Some(id) = proxy
            && let Some(proxy) = self.tree.proxy(id).cloned()
            && let Some(form) = &mut self.form
        {
            form.rebase_proxy(&proxy);
        }
    }

    /// A connection's form offers the shared credentials while the setting is on and one exists.
    pub(super) fn fit_form(&mut self) {
        let offer = self.tree.offer_credentials && !self.tree.credentials().is_empty();
        if let Some(form) = &mut self.form {
            form.offer_shared = offer;
        }
    }
}
