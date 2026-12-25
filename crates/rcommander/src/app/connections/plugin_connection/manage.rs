//! The manager's side of a plugin's connection: the list, a new one, the form that follows the
//! tree, saving - after the master-password prompt when a secret is stored -, and opening one in
//! the active panel.

use iced::Task;
use rc_engine::{
    Command, ConnectionPluginInfo, FolderId, Outcome, PluginConnectionId, PluginConnectionsOutcome,
};

use super::{KIND_STOP, PluginConnMsg, PluginForm, kept, state_text};
use crate::{
    app::{
        App, Effect, Message,
        connections::{ConnMsg, ConnectionManager, Focus, TreeItem, form::Form, jobs::Then, run},
    },
    i18n::{error_text, t},
};

/// The connection plugins installed and switched on, as `plugin_connections.list` answers them.
#[derive(Debug, Default)]
pub struct PluginKinds {
    pub plugins: Vec<ConnectionPluginInfo>,
    /// The list was read once.
    read: bool,
    /// Counts the forms made.
    forms: u32,
}

impl PluginKinds {
    fn get(&self, id: &str) -> Option<ConnectionPluginInfo> {
        self.plugins.iter().find(|plugin| plugin.id == id).cloned()
    }

    fn next(&mut self) -> u32 {
        self.forms = self.forms.wrapping_add(1);
        self.forms
    }
}

/// Reads the plugins' connections and the plugins that have them.
pub fn list_plugin_connections() -> Effect {
    run(Then::PluginConnections, Command::ListPluginConnections {})
}

impl ConnectionManager {
    pub(in crate::app::connections) fn on_plugin_connection(
        &mut self,
        message: PluginConnMsg,
    ) -> Vec<Effect> {
        match message {
            PluginConnMsg::Kind(plugin) => self.new_of_kind(plugin.as_deref()),
            message => {
                if let Some(form) = self.plugin_form.as_mut() {
                    form.edit(message);
                    self.focus = Focus::Ring;
                }
                Vec::new()
            }
        }
    }

    /// A new connection's form for a server (`None`) or for the plugin `plugin`; its name and
    /// folder stay. The keyboard stays on the choice, whose arrows go through the kinds: the form
    /// around it is another one, so the choice is given the keyboard again (RC-130-38).
    fn new_of_kind(&mut self, plugin: Option<&str>) -> Vec<Effect> {
        let (name, folder): (String, Option<FolderId>) = match (&self.plugin_form, &self.form) {
            (Some(form), _) => (form.name.clone(), form.folder),
            (None, Some(form)) => (form.name.clone(), form.folder),
            (None, None) => (String::new(), self.tree.target_folder(self.tree.current())),
        };
        let Some(plugin) = plugin else {
            self.plugin_form = None;
            let mut form = Form::new(folder);
            form.dirty = !name.is_empty();
            form.name = name;
            self.form = Some(form);
            self.fit_form();
            self.focus = Focus::Ring;
            return vec![Effect::FocusHere(KIND_STOP)];
        };
        let Some(asks) = self.plugin_kinds.get(plugin) else {
            return Vec::new();
        };
        let mut form = PluginForm::new(self.plugin_kinds.next(), asks, folder);
        form.name = name;
        self.form = None;
        self.plugin_form = Some(form);
        self.focus = Focus::Ring;
        vec![Effect::FocusHere(KIND_STOP)]
    }

    /// The form follows the tree (`follow.rs`): whether the right side is a plugin connection's -
    /// a new one, one with edits, or the one at the cursor as stored now.
    pub(in crate::app::connections) fn refresh_plugin_form(&mut self) -> bool {
        if let Some(form) = &mut self.plugin_form {
            let Some(id) = form.id else {
                if let Some(asks) = self.plugin_kinds.get(&form.plugin) {
                    form.ask_anew(Some(asks));
                }
                return true;
            };
            if form.dirty
                && let Some(info) = self.tree.plugins.iter().find(|info| info.id == id)
            {
                form.rebase(info, self.plugin_kinds.get(&info.plugin));
                return true;
            }
        }
        self.plugin_form = None;
        let edited = self.form.as_ref().is_some_and(|form| form.dirty);
        let Some(TreeItem::Plugin(id)) = self.tree.current().filter(|_| !edited) else {
            return false;
        };
        let number = self.plugin_kinds.next();
        self.plugin_form = self
            .tree
            .plugin(id)
            .map(|info| PluginForm::of(number, info, self.plugin_kinds.get(&info.plugin)));
        self.plugin_form.is_some()
    }

    /// Saves the form; a secret to store waits for an open vault.
    pub(in crate::app::connections) fn save_plugin_connection(&mut self) -> Vec<Effect> {
        let Some(form) = self.plugin_form.as_mut().filter(|form| form.can_save()) else {
            return Vec::new();
        };
        let number = form.number;
        let Some(request) = form.request() else {
            self.note = Some((t!("connections.invalid").to_owned(), true));
            return Vec::new();
        };
        let secrets = !request.secrets.is_empty();
        self.send_save(
            secrets,
            run(
                Then::PluginSaved(number),
                Command::SavePluginConnection(request),
            ),
        )
    }

    /// The answer to the save of the form `number`: one no longer shown changes no other form.
    pub(in crate::app::connections) fn plugin_connection_saved(
        &mut self,
        number: u32,
        result: Result<Outcome, &'static str>,
    ) -> Vec<Effect> {
        self.busy = false;
        let shown = self
            .plugin_form
            .as_mut()
            .filter(|form| form.number == number);
        match (result, shown) {
            (Ok(Outcome::PluginConnections(outcome)), shown) => {
                if let (PluginConnectionsOutcome::Saved { connection }, Some(form)) =
                    (*outcome, shown)
                {
                    form.saved(connection);
                    self.tree.cursor = Some(TreeItem::Plugin(connection));
                    self.note = Some((t!("connections.saved").to_owned(), false));
                }
                // The event brings the stored state; read it in any case.
                vec![list_plugin_connections()]
            }
            (Ok(_), _) => Vec::new(),
            (Err(code), Some(_)) => {
                let mut effects = self.save_failed(code);
                if code == "plugin_connection_changed" {
                    // Stored otherwise by another window: the form learns how.
                    effects.push(list_plugin_connections());
                }
                effects
            }
            (Err(code), None) => {
                self.note = Some((error_text(code), true));
                Vec::new()
            }
        }
    }

    /// The list: rows of the tree, and what a new connection can be.
    pub(in crate::app::connections) fn plugin_connections_listed(
        &mut self,
        result: Result<Outcome, &'static str>,
    ) -> Vec<Effect> {
        let outcome = match result {
            Ok(Outcome::PluginConnections(outcome)) => *outcome,
            Ok(_) => return Vec::new(),
            Err(code) => {
                // A run without plugins has none of their connections: nothing to say.
                if code != "plugins_unavailable" {
                    self.note = Some((error_text(code), true));
                }
                return Vec::new();
            }
        };
        let PluginConnectionsOutcome::Listed {
            connections,
            plugins,
        } = outcome
        else {
            return Vec::new();
        };
        self.tree.plugins = connections;
        self.plugin_kinds.plugins = plugins;
        let first = !std::mem::replace(&mut self.plugin_kinds.read, true);
        // The manager closed on a plugin's connection, and the tree came before this list.
        if first
            && self.started
            && matches!(self.start, Some(TreeItem::Plugin(_)))
            && self
                .form
                .as_ref()
                .is_none_or(|form| form.id().is_some() && !form.dirty)
        {
            self.started = false;
            return self.place_start();
        }
        self.refresh_form();
        Vec::new()
    }

    /// Whether `item` can get another name or folder: a plugin's connection only while its
    /// plugin can be asked.
    pub(in crate::app::connections) fn can_change(&self, item: TreeItem) -> bool {
        match item {
            TreeItem::Plugin(id) => self
                .tree
                .plugin(id)
                .is_some_and(|info| kept(info).is_some()),
            _ => true,
        }
    }

    /// [`Self::can_change`] turned round, the note saying why.
    pub(in crate::app::connections) fn refuses_change(&mut self, item: TreeItem) -> bool {
        if self.can_change(item) {
            return false;
        }
        if let TreeItem::Plugin(id) = item {
            self.say_not_ready(id);
        }
        true
    }

    fn say_not_ready(&mut self, id: PluginConnectionId) {
        if let Some(info) = self.tree.plugin(id) {
            let text = t!(
                "plugin_connection.not_now",
                name = info.name,
                reason = state_text(info)
            );
            self.note = Some((text, true));
        }
    }

    /// Enter, a double click or Open: the connection's files in the active panel, or the note why
    /// not.
    pub(in crate::app::connections) fn open_plugin_connection(
        &mut self,
        id: PluginConnectionId,
    ) -> Vec<Effect> {
        if !self.tree.plugin(id).is_some_and(|info| info.ready) {
            self.say_not_ready(id);
            return Vec::new();
        }
        let open = ConnMsg::Plugin(PluginConnMsg::Open(id));
        vec![Effect::Task(Task::done(Message::Connections(open)))]
    }
}

impl App {
    /// The manager closes and the active panel shows the connection's files; a locked vault and
    /// an unknown certificate ask as for every location the window opens.
    pub(in crate::app::connections) fn show_plugin_connection(
        &mut self,
        id: PluginConnectionId,
    ) -> Vec<Effect> {
        let info = self
            .connections
            .as_ref()
            .and_then(|manager| manager.tree.plugin(id));
        let Some(drive) = info.map(|info| format!("plugin:{}:{id}", info.plugin)) else {
            return Vec::new();
        };
        let panel = self.active;
        let mut effects = self.drop_connections();
        let command = Command::ChangeDrive {
            panel: Some(panel),
            drive,
        };
        effects.push(Effect::Dispatch(panel, vec![command]));
        effects
    }
}
