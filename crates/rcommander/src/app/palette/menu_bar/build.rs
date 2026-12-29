//! The menus made from [`MENUS`] or, in the easy view, [`EASY_MENUS`]: the palette's rows with
//! their labels and keys, submenus with
//! theirs, for the system's bar and the drawn one alike.

use rc_engine::Keymap;

use super::{EASY_MENUS, MENUS, Menu, Slot};
use crate::{
    app::palette::{Entry, user_commands, workspaces},
    i18n,
    platform::menu_bar::{BarItem, BarMenu},
};

/// The menus as the system shows them: each title and entry its label, an entry's key after a
/// tab (Windows draws it right-aligned). Entries the palette does not offer are left out, then
/// separators at either end or twice in a row, then menus left empty.
pub fn build(menus: &[Menu], keymap: &Keymap, entries: &[Entry]) -> Vec<BarMenu> {
    menus
        .iter()
        .map(|menu| BarMenu {
            title: i18n::code_text("menubar.title", menu.id),
            items: items(menu, keymap, entries),
        })
        .filter(|menu| !menu.items.is_empty())
        .collect()
}

fn items(menu: &Menu, keymap: &Keymap, entries: &[Entry]) -> Vec<BarItem> {
    // The Workspaces menu starts with the workspaces (RC-100-68).
    let mut items: Vec<BarItem> = workspaces::menu_items(menu.id, keymap);
    fill(&mut items, menu.slots, keymap, entries);
    // The Start menu ends with its entries (RC-100-86).
    let start = user_commands::menu_items(menu.id, keymap);
    if !start.is_empty() && items.last().is_some_and(|last| *last != BarItem::Separator) {
        items.push(BarItem::Separator);
    }
    items.extend(start);
    if items.last() == Some(&BarItem::Separator) {
        items.pop();
    }
    items
}

/// Adds what `slots` show to `items`; a submenu left empty is left out.
fn fill(items: &mut Vec<BarItem>, slots: &[Slot], keymap: &Keymap, entries: &[Entry]) {
    for slot in slots {
        let id = match slot {
            Slot::Separator => {
                if items.last().is_some_and(|last| *last != BarItem::Separator) {
                    items.push(BarItem::Separator);
                }
                continue;
            }
            Slot::Submenu(id, slots) => {
                let mut inner = Vec::new();
                fill(&mut inner, slots, keymap, entries);
                if !inner.is_empty() {
                    items.push(BarItem::Submenu {
                        text: i18n::code_text("menubar.sub", id),
                        items: inner,
                    });
                }
                continue;
            }
            Slot::Entry(name) if !entries.iter().any(|entry| entry.name == *name) => continue,
            Slot::Entry(id) | Slot::Dialog(id, _) => *id,
        };
        let label = i18n::code_text("menubar", id);
        let text = match key_of(keymap, id) {
            Some(key) => format!("{label}\t{key}"),
            None => label,
        };
        items.push(BarItem::Entry { id, text });
    }
}

/// The first key the keymap gives `name`, as the palette prints it: a key named by place as the
/// active layout prints it.
pub fn key_of(keymap: &Keymap, name: &str) -> Option<String> {
    let binding = keymap
        .bindings()
        .iter()
        .find(|binding| binding.name == name);
    let window = keymap.window().iter().find(|key| key.name == name);
    binding
        .map(|binding| crate::keymap::label(&binding.chord))
        .or_else(|| window.map(|key| crate::keymap::label(&key.chord)))
}

/// The slot of the entry `id`, in any menu.
pub fn slot(id: &str) -> Option<Slot> {
    MENUS
        .iter()
        .chain(EASY_MENUS)
        .flat_map(|menu| Slot::all(menu.slots))
        .find(|slot| match slot {
            Slot::Entry(name) | Slot::Dialog(name, _) => *name == id,
            Slot::Separator | Slot::Submenu(..) => false,
        })
}
