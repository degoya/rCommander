//! The name of a new or renamed node, typed in the tree where it stands (`rcubes::list::Rename`).
//! The field is the list's own and has no id, so the keyboard goes to it by its place: the one
//! field inside the tree's list.

use iced::{
    Rectangle, Vector,
    advanced::widget::{
        Id, Operation, operate,
        operation::{Focusable, Scrollable},
    },
};
use rc_engine::{
    Command, ConnectionPatch, CredentialFields, CredentialPatch, Outcome, ProxyFields, ProxyPatch,
    SaveCredentialRequest, SaveProxyRequest,
};
use rcubes::list::Naming;

use super::{
    ConnectionManager, Focus, NameFor, Pending, TreeItem, jobs::Then, plugin_connection::kept, run,
    tree_actions::unfocus, view::TREE_SCROLL_ID,
};
use crate::{app::Effect, i18n::error_text};

/// The refusals that are about the name itself: another one can do.
const NAME_CODES: [&str; 3] = ["name_empty", "name_invalid", "name_taken"];

/// A name on its way to the engine.
#[derive(Debug)]
pub struct SentName {
    /// Which one: an answer to an earlier name leaves this one alone.
    number: u32,
    target: NameFor,
    text: String,
    /// The cursor as it was, to see whether the person went on elsewhere since.
    cursor: Option<TreeItem>,
}

impl ConnectionManager {
    /// What the name field says. Escape reaches the manager as a key too (`keys.rs`), which drops
    /// the name; Enter, Tab and a press elsewhere take it (owner, 2026-12-31).
    pub(super) fn on_naming(&mut self, naming: Naming) -> Vec<Effect> {
        match (naming, &mut self.pending) {
            (Naming::Typed(typed), Some(Pending::Name { text, .. })) => *text = typed,
            (Naming::Take, Some(Pending::Name { .. })) => return self.submit_name(),
            (Naming::Left, _) => return self.leave_name(),
            _ => {}
        }
        Vec::new()
    }

    /// Enter in the name field: the folder is made, or the item renamed.
    pub(super) fn submit_name(&mut self) -> Vec<Effect> {
        let Some((target, text)) = self.typed_name() else {
            return Vec::new();
        };
        self.focus = Focus::Tree;
        if text.is_empty() {
            self.note = Some((error_text("name_empty"), true));
            return Vec::new();
        }
        let mut effects = self.send_name(target, text);
        effects.push(unfocus());
        effects
    }

    /// The field is left: a name that is there and new is taken as with Enter, an empty one
    /// dropped. The keyboard stays where the press put it.
    pub(super) fn leave_name(&mut self) -> Vec<Effect> {
        match self.typed_name() {
            Some((target, text)) if !text.is_empty() => self.send_name(target, text),
            _ => Vec::new(),
        }
    }

    /// Closes the name field; what it is for and what stands in it.
    fn typed_name(&mut self) -> Option<(NameFor, String)> {
        if !matches!(self.pending, Some(Pending::Name { .. })) {
            return None;
        }
        match self.pending.take() {
            Some(Pending::Name { target, text }) => Some((target, text.trim().to_owned())),
            _ => None,
        }
    }

    /// Sends the name, unless it is the one the node has.
    fn send_name(&mut self, target: NameFor, text: String) -> Vec<Effect> {
        if matches!(target, NameFor::Rename(item) if self.tree.name_of(item) == text) {
            return Vec::new();
        }
        let Some(command) = self.name_command(target, text.clone()) else {
            return Vec::new();
        };
        let number = self
            .sent_name
            .as_ref()
            .map_or(0, |sent| sent.number.wrapping_add(1));
        self.sent_name = Some(SentName {
            number,
            target,
            text,
            cursor: self.tree.cursor,
        });
        vec![run(Then::Named(number), command)]
    }

    fn name_command(&mut self, target: NameFor, name: String) -> Option<Command> {
        Some(match target {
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
                let mut place = self.tree.plugin(id).and_then(kept)?;
                place.name = name;
                Command::PlacePluginConnection(place)
            }
        })
    }

    /// The engine's answer to a name. The cursor goes to the node, and a name it refuses stands in
    /// its field again; both only while the person is still where the name was typed.
    pub(super) fn named(
        &mut self,
        number: u32,
        result: Result<Outcome, &'static str>,
    ) -> Vec<Effect> {
        let sent = self.sent_name.take_if(|sent| sent.number == number);
        let here = sent.filter(|sent| {
            self.focus == Focus::Tree
                && self.tree.cursor == sent.cursor
                && self.pending.is_none()
                && self.edit.menu.is_none()
        });
        match (result, here) {
            (Err(code), Some(sent)) if NAME_CODES.contains(&code) => {
                self.note = Some((error_text(code), true));
                self.pending = Some(Pending::Name {
                    target: sent.target,
                    text: sent.text,
                });
                vec![name_takes_keys()]
            }
            // The tree's events bring the new name.
            (Ok(_), None) => Vec::new(),
            (result, _) => self.answer(Then::Select, result),
        }
    }
}

/// The keyboard goes to the name field; the list marks its text.
pub(super) fn name_takes_keys() -> Effect {
    Effect::Task(operate(GiveKeys::default()).discard())
}

/// Focuses the field inside the tree's list and takes the keys from every other.
#[derive(Default)]
struct GiveKeys {
    /// The tree's list was just met: what it holds comes next.
    met: bool,
    inside: bool,
}

impl Operation<()> for GiveKeys {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<()>)) {
        let before = self.inside;
        self.inside |= std::mem::take(&mut self.met);
        operate(self);
        self.inside = before;
    }

    fn scrollable(
        &mut self,
        id: Option<&Id>,
        _bounds: Rectangle,
        _content_bounds: Rectangle,
        _translation: Vector,
        _state: &mut dyn Scrollable,
    ) {
        self.met = id == Some(&Id::new(TREE_SCROLL_ID));
    }

    fn focusable(&mut self, _id: Option<&Id>, _bounds: Rectangle, state: &mut dyn Focusable) {
        if self.inside {
            state.focus();
        } else {
            state.unfocus();
        }
    }
}

#[cfg(test)]
#[path = "tree_name_tests.rs"]
mod tests;
