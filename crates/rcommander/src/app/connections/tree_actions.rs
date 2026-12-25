//! What the tree does: new folders and connections, renaming, deleting after a question, moving
//! by Ctrl+X and Ctrl+V or by dragging (where it drops: `drop.rs`), duplicating (Shift+F5,
//! RC-050-15) and the drive-bar mark of a connection or a folder. Each is one command; the tree
//! comes back through the engine's event.

use rc_engine::{
    Command, ConnectionId, ConnectionPatch, CredentialFields, CredentialPatch, FolderId, Outcome,
    ProxyFields, ProxyPatch, SaveCredentialRequest, SaveProxyRequest,
};

use super::{
    ConnectionManager, Focus, NameFor, Pending, TreeItem,
    arrange::moved,
    drop::{DropAt, Zone},
    form::{Field, Form},
    jobs::Then,
    keys::focus_id,
    plugin_connection::kept,
    run,
    tree::contents,
    tree_edit::TreeEdit,
    vault::{AfterVault, Ask, Retry},
    view::NAME_FIELD,
};
use crate::{
    app::Effect,
    i18n::{error_text, t},
};

impl ConnectionManager {
    /// Insert: an empty form for a connection in the folder at the cursor.
    pub(super) fn new_connection(&mut self) -> Vec<Effect> {
        let folder = self.tree.target_folder(self.tree.current());
        self.plugin_form = None;
        self.form = Some(Form::new(folder));
        self.fit_form();
        self.pending = None;
        self.focus = Focus::Field(Field::Name);
        vec![focus_id(Field::Name.id())]
    }

    /// F7 (`parent` `None`: the folder at the cursor): a name for a new folder.
    pub(super) fn ask_name(&mut self, parent: Option<FolderId>) -> Vec<Effect> {
        let parent = parent.or_else(|| self.tree.target_folder(self.tree.current()));
        self.pending = Some(Pending::Name {
            target: NameFor::NewFolder(parent),
            text: t!("connections.new_folder_name").to_owned(),
        });
        vec![focus_id(NAME_FIELD), select_all(NAME_FIELD)]
    }

    /// Shift+F5 or the button: a copy of the connection at the cursor, secrets included.
    pub(super) fn duplicate(&mut self) -> Vec<Effect> {
        let Some(TreeItem::Connection(id)) = self.tree.current() else {
            self.note = Some((t!("connections.duplicate_none").to_owned(), true));
            return Vec::new();
        };
        self.pending = None;
        vec![run(
            Then::Duplicated(id),
            Command::DuplicateConnection { id },
        )]
    }

    /// The copy of `id`: the cursor on it and its name open to change, as F2 does; a locked
    /// vault asks for the master password and duplicates again.
    pub(super) fn duplicated(
        &mut self,
        id: ConnectionId,
        result: Result<Outcome, &'static str>,
    ) -> Vec<Effect> {
        match result {
            Ok(Outcome::Connection { connection }) => {
                let item = TreeItem::Connection(connection.id);
                self.tree.cursor = Some(item);
                self.show(Some(item));
                self.focus = Focus::Tree;
                self.pending = Some(Pending::Name {
                    target: NameFor::Rename(item),
                    text: connection.name,
                });
                vec![focus_id(NAME_FIELD), select_all(NAME_FIELD)]
            }
            Ok(_) => Vec::new(),
            Err(code) => match Ask::for_code(code) {
                Some(ask) => {
                    self.vault = Some(ask.state());
                    let again = Command::DuplicateConnection { id };
                    let retry = Retry::Manager(Then::Duplicated(id), Box::new(again));
                    self.ask_vault(ask, AfterVault::Retry(retry))
                }
                None => {
                    self.note = Some((error_text(code), true));
                    Vec::new()
                }
            },
        }
    }

    /// F2: the name of the folder or connection at the cursor, to change.
    pub(super) fn ask_rename(&mut self) -> Vec<Effect> {
        let Some(item) = self.tree.current() else {
            return Vec::new();
        };
        if self.refuses_change(item) {
            return Vec::new();
        }
        self.pending = Some(Pending::Name {
            target: NameFor::Rename(item),
            text: self.tree.name_of(item),
        });
        vec![focus_id(NAME_FIELD), select_all(NAME_FIELD)]
    }

    /// Enter in the name field: the folder is made, or the item renamed.
    pub(super) fn submit_name(&mut self) -> Vec<Effect> {
        let Some(Pending::Name { target, text }) = self.pending.take() else {
            return Vec::new();
        };
        self.focus = Focus::Tree;
        let name = text.trim().to_owned();
        if name.is_empty() {
            self.note = Some((error_text("name_empty"), true));
            return Vec::new();
        }
        let command = match target {
            NameFor::NewFolder(parent_id) => {
                if let Some(parent) = parent_id {
                    self.tree.fold(parent, Some(true));
                }
                Command::CreateFolder { parent_id, name }
            }
            NameFor::Rename(TreeItem::Folder(id)) => Command::RenameFolder { id, name },
            NameFor::Rename(TreeItem::Connection(id)) => Command::UpdateConnection {
                id,
                patch: ConnectionPatch {
                    name: Some(name),
                    ..ConnectionPatch::default()
                },
            },
            NameFor::Rename(TreeItem::Credential(id)) => {
                Command::SaveCredential(SaveCredentialRequest {
                    fields: CredentialFields::Update {
                        id,
                        patch: CredentialPatch {
                            name: Some(name),
                            ..CredentialPatch::default()
                        },
                    },
                    secrets: Vec::new(),
                })
            }
            NameFor::Rename(TreeItem::Proxy(id)) => Command::SaveProxy(SaveProxyRequest {
                fields: ProxyFields::Update {
                    id,
                    patch: ProxyPatch {
                        name: Some(name),
                        ..ProxyPatch::default()
                    },
                },
                password: None,
            }),
            NameFor::Rename(TreeItem::Plugin(id)) => {
                let Some(mut place) = self.tree.plugin(id).and_then(kept) else {
                    return vec![unfocus()];
                };
                place.name = name;
                Command::PlacePluginConnection(place)
            }
        };
        vec![run(Then::Select, command), unfocus()]
    }

    /// F8 or Delete: the question, with what a folder holds or how many connections use a
    /// shared credential; a proxy in use is refused at once, as the engine would (RC-130-76).
    pub(super) fn ask_delete(&mut self) -> Vec<Effect> {
        let Some(item) = self.tree.current() else {
            return Vec::new();
        };
        let (folders, connections) = match item {
            TreeItem::Folder(id) => self
                .tree
                .folder(id)
                .map_or((1, 0), |node| contents(node, &self.tree.plugins)),
            TreeItem::Connection(_) | TreeItem::Plugin(_) => (0, 1),
            TreeItem::Credential(id) => (0, self.tree.credential(id).map_or(0, |c| c.connections)),
            TreeItem::Proxy(id) => {
                if self.tree.proxy(id).is_some_and(|p| p.connections > 0) {
                    self.note = Some((error_text("proxy_in_use"), true));
                    return Vec::new();
                }
                (0, 0)
            }
        };
        self.pending = Some(Pending::Delete {
            item,
            folders,
            connections,
        });
        Vec::new()
    }

    /// Yes to the question: the item goes, a folder with everything inside it; the cursor moves
    /// to its neighbour.
    pub(super) fn confirm_delete(&mut self) -> Vec<Effect> {
        let Some(Pending::Delete { item, .. }) = self.pending.take() else {
            return Vec::new();
        };
        self.tree.cursor = self.tree.neighbour(item);
        if self.clipboard == Some(item) {
            self.clipboard = None;
        }
        let command = match item {
            TreeItem::Folder(id) => Command::DeleteFolder {
                id,
                recursive: true,
            },
            TreeItem::Connection(id) => Command::DeleteConnection { id },
            TreeItem::Credential(id) => Command::DeleteCredential { id },
            TreeItem::Proxy(id) => Command::DeleteProxy { id },
            TreeItem::Plugin(id) => Command::DeletePluginConnection { connection: id },
        };
        self.show(self.tree.cursor);
        vec![run(Then::Changed, command)]
    }

    /// Ctrl+X: the item at the cursor waits for Ctrl+V; a proxy sits in no folder and stays.
    pub(super) fn cut(&mut self) {
        let current = self.tree.current();
        self.clipboard = current.filter(|item| !matches!(item, TreeItem::Proxy(_)));
        if self.clipboard.is_some() {
            self.note = Some((t!("connections.cut").to_owned(), false));
        }
    }

    /// Ctrl+V: the cut item moves into the folder at the cursor.
    pub(super) fn paste(&mut self) -> Vec<Effect> {
        let Some(item) = self.clipboard.take() else {
            return Vec::new();
        };
        let target = self.tree.target_folder(self.tree.current());
        self.note = None;
        self.move_into(item, target)
    }

    /// `item` into `folder` (the root for `None`), after what is there.
    fn move_into(&mut self, item: TreeItem, folder: Option<FolderId>) -> Vec<Effect> {
        if self.tree.parent_of(item) == folder || self.refuses_change(item) {
            return Vec::new();
        }
        if let Some(folder) = folder {
            self.tree.fold(folder, Some(true));
        }
        self.tree.cursor = Some(item);
        let Some(command) = moved(&self.tree, item, folder, None) else {
            return Vec::new();
        };
        vec![run(Then::Select, command)]
    }

    /// A row pressed: the cursor goes there and a drag may start.
    pub(super) fn press(&mut self, item: TreeItem) -> Vec<Effect> {
        self.drag = Some(item);
        self.edit = TreeEdit::default();
        self.focus = Focus::Tree;
        self.pending = None;
        if self.tree.cursor != Some(item) {
            self.tree.cursor = Some(item);
            self.show(Some(item));
        }
        vec![unfocus()]
    }

    /// Released over a row: a drag from another row drops before, into or after it, as the
    /// pointer last stood on it (`drop.rs`, RC-100-63); without a move seen, into a folder and
    /// after anything else.
    pub(super) fn release(&mut self, target: TreeItem) -> Vec<Effect> {
        let zone = match self.edit.hover {
            Some(DropAt::Row(on, zone)) if on == target => zone,
            _ if matches!(target, TreeItem::Folder(_)) => Zone::Into,
            _ => Zone::After,
        };
        self.drop_at(DropAt::Row(target, zone))
    }

    /// Enter or a double click: a folder opens or closes, an SSH server opens in the active
    /// panel (`remote.rs`), a plugin's connection there too, a shared credential's or a proxy's
    /// name takes the keys.
    pub(super) fn activate(&mut self, item: TreeItem) -> Vec<Effect> {
        match item {
            TreeItem::Folder(id) => self.tree.fold(id, None),
            TreeItem::Connection(id) => return self.open_connection(id),
            TreeItem::Plugin(id) => return self.open_plugin_connection(id),
            TreeItem::Credential(_) | TreeItem::Proxy(_) => {
                self.focus = Focus::Field(Field::Name);
                return vec![focus_id(Field::Name.id())];
            }
        }
        Vec::new()
    }

    /// Space: the connection at the cursor is listed in the drive bar, or no longer; a folder
    /// is a button there, or no longer (RC-100-63).
    pub(super) fn toggle_favourite(&mut self) -> Vec<Effect> {
        match self.tree.current() {
            Some(TreeItem::Connection(id)) => {
                let favourite = !self.is_favourite(id);
                vec![run(Then::Drives, Command::SetFavourite { id, favourite })]
            }
            Some(TreeItem::Folder(id)) => self.toggle_folder_favourite(id),
            _ => Vec::new(),
        }
    }
}

fn select_all(id: &'static str) -> Effect {
    Effect::Task(iced::widget::operation::select_all(iced::widget::Id::new(
        id,
    )))
}

/// Takes the keys from every text field: the tree has them.
pub(super) fn unfocus() -> Effect {
    focus_id(super::form::NO_FIELD)
}
