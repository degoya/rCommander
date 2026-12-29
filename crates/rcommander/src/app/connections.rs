//! The connection manager (RC-050-04): a dialog with the connection tree on the left and the
//! form of one connection on the right, after a small Remote Desktop Manager for SSH. Ctrl+F
//! opens it, as in Total Commander (`connections.manager`), and so does the status bar.
//!
//! The manager keeps no data of its own: the tree, the drive bar's marks, the vault's state and
//! the login scripts are the engine's, read through commands (`jobs.rs`) and read again when
//! the engine announces a change - so a connection an agent creates over MCP appears at once.
//! The keyboard does everything (`keys.rs`), and the toolbar and context menu show it
//! (`tree_edit.rs`, RC-100-63); the mouse adds clicks and dragging (`drop.rs`).
//! Secrets are typed into fields that never show a stored value; the master password is asked
//! only when one is about to be stored (`vault.rs`). The ssh_config import of RC-050-06 is a
//! page of the dialog (`import.rs`), as is the import from Remote Desktop Manager (`rdm_import.rs`,
//! RC-050-11); so is the Total Commander import, which the settings open (`tc_import.rs`,
//! RC-050-10). Shared credentials (RC-050-12) are rows of the tree with a form of their own
//! (`credentials.rs`), offered while the setting `vault.shared_credentials` is on; so are the
//! connections of connection plugins (`plugin_connection.rs`, RC-130-09) and the proxies SSH
//! connections go through (`proxies.rs`, RC-130-76).

mod answers;
mod arrange;
mod credentials;
mod drop;
mod events;
mod follow;
mod form;
mod forwards;
mod held;
mod import;
pub(super) mod inventory;
mod item;
mod jobs;
mod key_setup;
mod keys;
mod login_password;
mod open;
mod plugin_connection;
mod preview;
mod proxies;
mod rdm_import;
mod remote;
mod root_files;
mod save;
mod session;
mod source_access;
mod sources;
mod start;
mod tc_import;
mod tree;
mod tree_actions;
mod tree_edit;
#[cfg(test)]
mod tree_fixture;
mod tree_menu;
mod vault;
mod view;

use std::collections::HashMap;

use rc_engine::{
    AuthMethod, Command, ConnectionId, ConnectionKind, DefaultView, EngineEvent, Outcome,
    SecretKind, VaultStateKind,
};
use rc_vault::SecretString;

pub use self::events::concerns;
pub use self::item::TreeItem;
pub use self::jobs::{ConnJob, Then};
pub use self::key_setup::KeySetupMsg;
pub use self::keys::Focus;
#[cfg(test)]
pub(super) use self::view::TREE_STOP_ID;
use self::{
    form::Form, import::ImportDialog, rdm_import::RdmImportDialog, sources::SourcePanel,
    tc_import::TcImportDialog, tree::TreeState,
};
pub(super) use self::{
    form::{Edit, Field},
    import::ImportMsg,
    login_password::LoginPasswordMsg,
    rdm_import::RdmImportMsg,
    sources::SourceMsg,
    tc_import::TcImportMsg,
    vault::{AfterVault, VaultPrompt},
    view::{FILTER_FIELD, VAULT_FIELD, body, layer, prompt_body, prompt_title, title},
};
use super::{App, Effect, Message, trust};

/// A name being typed into the tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NameFor {
    /// A new folder in this folder (the root for `None`).
    NewFolder(Option<rc_engine::FolderId>),
    Rename(TreeItem),
}

/// A question of the tree that waits for Enter or Escape.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pending {
    Name {
        target: NameFor,
        text: String,
    },
    /// Delete this, with what it holds.
    Delete {
        item: TreeItem,
        folders: u64,
        connections: u64,
    },
}

/// The open manager.
#[derive(Debug, Default)]
pub struct ConnectionManager {
    pub tree: TreeState,
    /// The connection shown on the right; `None` before one is chosen.
    pub form: Option<Form>,
    /// The form of a plugin's connection, shown in its place (RC-130-09).
    pub plugin_form: Option<plugin_connection::PluginForm>,
    /// The plugins that have connections, for a new one's form.
    pub plugin_kinds: plugin_connection::PluginKinds,
    pub focus: Focus,
    pub pending: Option<Pending>,
    /// Cut with Ctrl+X, moved with Ctrl+V.
    pub clipboard: Option<TreeItem>,
    /// Pressed in the tree and not yet released.
    pub drag: Option<TreeItem>,
    /// Where a drag would drop, and the tree's context menu (RC-100-63).
    pub edit: tree_edit::TreeEdit,
    /// The connections the drive bar lists.
    pub favourites: Vec<ConnectionId>,
    /// The trusted FTPS certificates, shown under an FTPS connection's form (RC-070-02).
    pub certificates: Vec<rc_db::TrustedCertificate>,
    /// The secret sources and the shown connection's references (RC-100-34).
    pub sources: SourcePanel,
    /// The shown SSH connection's port forwards (RC-110-03).
    pub forwards: forwards::ForwardPanel,
    /// The login scripts by id and name.
    pub scripts: Vec<(i64, String)>,
    /// The secrets each login script sends, by its id (RC-120-76).
    pub script_needs: HashMap<i64, form::ScriptNeeds>,
    /// The SSH sessions up or being set up (`Engine::ssh_sessions`).
    pub sessions: Vec<rc_engine::SessionStatus>,
    pub vault: Option<VaultStateKind>,
    pub prompt: Option<VaultPrompt>,
    /// The question for the password a login script sends (RC-120-76).
    pub login_password: Option<login_password::LoginPassword>,
    /// The question before a key is entered on a server, then its result (RC-130-82).
    pub key_setup: Option<key_setup::KeySetup>,
    /// The last outcome: a text, and whether it is an error.
    pub note: Option<(String, bool)>,
    /// A save runs.
    pub busy: bool,
    /// "Save and open": the connection opens once it is saved (RC-130-102).
    pub open_saved: bool,
    /// A connection test runs: the note says so and Test waits for its answer (RC-120-20).
    pub testing: bool,
    /// The import page, while it is shown.
    pub import: Option<ImportDialog>,
    /// The page of the import from Total Commander, while it is shown.
    pub tc_import: Option<TcImportDialog>,
    /// The page of the import from Remote Desktop Manager (RC-050-11), while it is shown.
    pub rdm_import: Option<RdmImportDialog>,
    /// The page of the server inventories (RC-100-39), while it is shown.
    pub inventory: Option<inventory::InventoryPage>,
    /// The page of the secret sources' addresses (RC-130-11), while it is shown.
    pub source_access: Option<source_access::SourceAccessPage>,
    /// The shown connection's files as root, as stored (RC-120-78).
    root: root_files::StoredRoot,
    /// Opened by the settings for that import alone: leaving its page closes the manager.
    pub import_only: bool,
    /// A key or Escape asked to close the dialog.
    pub close: bool,
    /// The row the cursor was on when the manager closed last in this run (RC-050-15).
    pub start: Option<TreeItem>,
    /// The first tree has put the cursor on its starting row.
    pub started: bool,
    /// Opened only for the master or the login password a connection needs: the question alone,
    /// closed with it.
    pub prompt_only: bool,
}

/// What the dialog's controls and the engine's answers say.
#[derive(Debug, Clone)]
pub enum ConnMsg {
    /// Ctrl+F or the status bar.
    Open,
    /// The manager with the form of a new connection ("+ Server", RC-130-103).
    OpenNew,
    Close,
    /// The answer to a command.
    Answer(Then, Box<Result<Outcome, &'static str>>),
    /// Connect, Test or "Set up key sign-in" was stopped by an open question for the person, with
    /// the failure's code (RC-130-101).
    Stopped(Then, trust::Asked, &'static str),
    Saved(Result<ConnectionId, &'static str>),
    /// Keys taken into the vault after an import, by host alias.
    KeysTaken(Vec<(String, Result<(), &'static str>)>),
    Filter(String),
    /// A row was pressed, released or double-clicked.
    Press(TreeItem),
    Release(TreeItem),
    Activate(TreeItem),
    NameInput(String),
    NameSubmit,
    /// The answer to the delete question.
    Confirm(bool),
    NewConnection,
    NewFolder,
    /// A copy of the connection at the cursor, with its secrets (RC-050-15).
    Duplicate,
    /// A new shared credential in the folder at the cursor (RC-050-12).
    NewCredential,
    /// The shared credential a connection points at; its own secrets for `None`.
    Shared(Option<rc_engine::CredentialId>),
    /// The jump host a connection goes through; directly for `None` (RC-110-03).
    Jump(Option<ConnectionId>),
    /// A new proxy; the one a connection goes through, directly for `None`; a proxy's kind
    /// (RC-130-76).
    NewProxy,
    Proxy(Option<rc_engine::ProxyId>),
    ProxyKind(rc_engine::ProxyKind),
    /// The port-forward panel under the form (RC-110-03).
    Forward(forwards::ForwardMsg),
    Edit(Edit),
    Secret(SecretKind, SecretString),
    Kind(ConnectionKind),
    Auth(AuthMethod),
    View(DefaultView),
    Script(Option<i64>),
    /// The theme of the light or the dark mode, by id; `None` for Default (RC-100-51).
    ThemeLight(Option<String>),
    ThemeDark(Option<String>),
    Toggle(Field),
    Reveal(bool),
    Save,
    SaveOpen,
    /// The master-password prompt: a field (`true` for the repetition), Enter, Escape.
    VaultInput(bool, SecretString),
    VaultSubmit,
    VaultCancel,
    /// The question for a login script's password (RC-120-76).
    LoginPassword(login_password::LoginPasswordMsg),
    /// "Set up key sign-in" of a stored SSH connection (RC-130-82).
    KeySetup(KeySetupMsg),
    Import(ImportMsg),
    /// The page of the import from Total Commander (RC-050-09).
    TcImport(TcImportMsg),
    /// The page of the import from Remote Desktop Manager (RC-050-11).
    RdmImport(RdmImportMsg),
    /// The page of the server inventories (RC-100-39).
    Inventory(inventory::InventoryMsg),
    /// The new addresses the person takes over, as they were shown (RC-130-84).
    TakeOver(Vec<rc_engine::inventory::SeenAddress>),
    SourceAccess(source_access::SourceAccessMsg),
    /// The form of a plugin's connection (RC-130-09).
    Plugin(plugin_connection::PluginConnMsg),
    /// Test, open or close a stored connection (`connections.test`, `.connect`, `.disconnect`).
    Test(ConnectionId),
    Connect(ConnectionId),
    Disconnect(ConnectionId),
    /// The login-script editor, over the manager (RC-050-08).
    LoginScripts,
    /// An SSH connection in the active panel, a shell on it, one command on it (RC-060-02,
    /// RC-060-03, RC-060-04).
    Files(ConnectionId),
    Terminal(ConnectionId),
    RunCommand(ConnectionId),
    /// Forget a trusted FTPS certificate, by its id (RC-070-02).
    ForgetCertificate(i64),
    /// The secret-source panel under the form (RC-100-34).
    Source(SourceMsg),
    /// After Tab: the id of the stop of the focus ring that has the keyboard (RC-080-16).
    Focused(Option<iced::widget::Id>),
    /// The tree's toolbar, its context menu and the dragging (RC-100-63).
    Tree(tree_edit::TreeMsg),
}

/// A command for the engine whose answer comes back as `then`.
fn run(then: Then, command: Command) -> Effect {
    Effect::Connections(ConnJob::Run(then, Box::new(command)))
}

impl App {
    /// A message of the dialog.
    pub(super) fn on_connections(&mut self, message: ConnMsg) -> Vec<Effect> {
        match message {
            ConnMsg::Open => self.open_connections(),
            ConnMsg::OpenNew => {
                let mut effects = self.open_connections();
                effects.extend(self.on_connections(ConnMsg::NewConnection));
                effects
            }
            ConnMsg::LoginScripts => self.open_login_scripts(),
            ConnMsg::Files(_) | ConnMsg::Terminal(_) | ConnMsg::RunCommand(_) => {
                self.connection_action(message)
            }
            ConnMsg::Plugin(plugin_connection::PluginConnMsg::Open(id)) => {
                self.show_plugin_connection(id)
            }
            // A question left open is a no.
            ConnMsg::Close => self.drop_connections(),
            ConnMsg::Answer(Then::KeySetup(_) | Then::KeySetupAnswer, result)
                if self.connections.is_none() =>
            {
                self.key_setup_unseen(*result)
            }
            // The note names the reason until the answer; without the manager nothing waits.
            ConnMsg::Stopped(then, question, code) => {
                if self.connections.is_none() {
                    return Vec::new();
                }
                let mut effects = self.trust_stopped(trust::Stopped {
                    question,
                    panel: self.active,
                    again: trust::Again::Manager(then),
                });
                effects.extend(self.on_connections(ConnMsg::Answer(then, Box::new(Err(code)))));
                effects
            }
            ConnMsg::Import(ImportMsg::Open) => {
                let wsl = import::wsl_roots(&self.drive_bar.drives);
                let Some(manager) = self.connections.as_mut() else {
                    return Vec::new();
                };
                manager.open_import(wsl)
            }
            ConnMsg::TcImport(TcImportMsg::Open) => self.open_tc_import(),
            ConnMsg::LoginPassword(
                message @ (LoginPasswordMsg::Needed { .. } | LoginPasswordMsg::NoVault(..)),
            ) => self.login_password_needed(message),
            message => {
                let Some(manager) = self.connections.as_mut() else {
                    return Vec::new();
                };
                let mut effects = manager.message(message);
                effects.extend(manager.panels_follow());
                effects.extend(self.close_connections_if_asked());
                effects
            }
        }
    }

    /// While the dialog is open, keys and clicks belong to it; `None` for a message it does
    /// not take.
    pub(super) fn connections_intercept(&mut self, message: &Message) -> Option<Vec<Effect>> {
        let manager = self.connections.as_mut()?;
        let effects = match message {
            Message::Key(chord) => manager.key(chord, false),
            Message::KeyCaptured(chord) => manager.key(chord, true),
            Message::Press => Vec::new(),
            _ => return None,
        };
        let mut effects = effects;
        effects.extend(manager.panels_follow());
        effects.extend(self.close_connections_if_asked());
        Some(effects)
    }

    /// An event of [`concerns`]. A change of the tree may change a connection's theme: the
    /// panels' themes are read again, whether the manager is open or not (RC-100-51).
    pub(super) fn on_connections_event(&mut self, event: &EngineEvent) -> Vec<Effect> {
        let mut effects = self.manager_event(event);
        if let EngineEvent::ConnectionTree { .. } = event {
            effects.push(Effect::Task(self.themes_task()));
        }
        effects
    }

    fn manager_event(&mut self, event: &EngineEvent) -> Vec<Effect> {
        if *event == EngineEvent::ConnectionManager {
            return self.open_connections();
        }
        if let EngineEvent::SecretNeeded { .. } = event {
            return self.secret_needed();
        }
        if let EngineEvent::CheckoutReasonNeeded { connection } = event {
            return self.checkout_reason_needed(*connection);
        }
        if let EngineEvent::Session { .. } = event {
            self.sessions_changed();
            return Vec::new();
        }
        let Some(manager) = self.connections.as_mut() else {
            return Vec::new();
        };
        match event {
            // The drive bar's servers follow the tree: a new root connection is one.
            EngineEvent::ConnectionTree { .. } => vec![
                run(Then::Tree, Command::ListConnections),
                // A deleted folder takes them with it.
                plugin_connection::list_plugin_connections(),
                run(Then::Drives, Command::ListDrives { refresh: false }),
            ],
            EngineEvent::Drives => vec![run(Then::Drives, Command::ListDrives { refresh: false })],
            EngineEvent::TrustedCertificatesChanged => vec![remote::list_certificates()],
            EngineEvent::PluginConnections => vec![plugin_connection::list_plugin_connections()],
            EngineEvent::Forward { connection, .. } => manager.forwards_changed(*connection),
            EngineEvent::SettingChanged { .. } => vec![credentials::read_setting()],
            EngineEvent::LoginScript { .. } => vec![run(Then::Scripts, Command::ListLoginScripts)],
            EngineEvent::VaultLocked => {
                manager.vault = Some(VaultStateKind::Locked);
                if let Some(form) = &mut manager.form {
                    form.reveal = false;
                }
                Vec::new()
            }
            EngineEvent::VaultUnlocked => {
                manager.vault = Some(VaultStateKind::Unlocked);
                Vec::new()
            }
            EngineEvent::VaultRemoved => {
                manager.vault = Some(VaultStateKind::Absent);
                Vec::new()
            }
            _ => Vec::new(),
        }
    }
}

impl ConnectionManager {
    fn message(&mut self, message: ConnMsg) -> Vec<Effect> {
        match message {
            ConnMsg::Open | ConnMsg::OpenNew | ConnMsg::Close | ConnMsg::LoginScripts => Vec::new(),
            ConnMsg::Test(_) | ConnMsg::Connect(_) | ConnMsg::Disconnect(_) => {
                self.session_message(message)
            }
            ConnMsg::Answer(then, result) => self.answer(then, *result),
            ConnMsg::Focused(id) => self.ring_moved(id.as_ref()),
            ConnMsg::Saved(result) => self.saved(result),
            ConnMsg::KeysTaken(taken) => self.keys_taken(taken),
            ConnMsg::Filter(text) => {
                self.tree.filter = text;
                self.focus = Focus::Filter;
                Vec::new()
            }
            ConnMsg::Tree(message) => self.on_tree(message),
            ConnMsg::Press(item) => self.press(item),
            ConnMsg::Release(item) => self.release(item),
            ConnMsg::Activate(item) => self.activate(item),
            ConnMsg::NameInput(text) => {
                if let Some(Pending::Name { text: typed, .. }) = &mut self.pending {
                    *typed = text;
                }
                Vec::new()
            }
            ConnMsg::NameSubmit => self.submit_name(),
            ConnMsg::Confirm(true) => self.confirm_delete(),
            ConnMsg::Confirm(false) => {
                self.pending = None;
                Vec::new()
            }
            ConnMsg::NewConnection => self.new_connection(),
            ConnMsg::NewFolder => self.ask_name(None),
            ConnMsg::Duplicate => self.duplicate(),
            ConnMsg::NewCredential => self.new_credential(),
            ConnMsg::NewProxy => self.new_proxy(),
            ConnMsg::ForgetCertificate(id) => self.forget_certificate(id),
            ConnMsg::Source(message) => self.on_source(message),
            ConnMsg::Forward(message) => self.on_forward(message),
            ConnMsg::Plugin(message) => self.on_plugin_connection(message),
            ConnMsg::Import(message) => self.on_import(message),
            ConnMsg::TcImport(message) => self.on_tc_import(message),
            ConnMsg::RdmImport(message) => self.on_rdm_import(message),
            ConnMsg::Inventory(message) => self.on_inventory(message),
            ConnMsg::TakeOver(seen) => self.take_over(seen),
            ConnMsg::SourceAccess(message) => self.on_source_access(message),
            ConnMsg::LoginPassword(message) => self.on_login_password(message),
            ConnMsg::KeySetup(message) => self.on_key_setup(message),
            message => self.form_message(message),
        }
    }

    /// Whether the drive bar lists `id`.
    fn is_favourite(&self, id: ConnectionId) -> bool {
        self.favourites.contains(&id)
    }
}

#[cfg(test)]
#[path = "connections_tests.rs"]
mod tests;
