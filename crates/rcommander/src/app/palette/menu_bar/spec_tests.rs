use super::*;

fn place(id: &str) -> usize {
    MENUS
        .iter()
        .position(|menu| menu.id == id)
        .unwrap_or_else(|| panic!("no menu {id}"))
}

/// RC-100-86: the Start menu takes Total Commander's place right after Configuration, the
/// Workspaces follow it, Help stays last.
#[test]
fn start_follows_configuration_and_workspaces_follow_start() {
    assert_eq!(place("start"), place("configuration") + 1);
    assert_eq!(place("workspaces"), place("start") + 1);
    assert_eq!(place("help"), MENUS.len() - 1);
}

/// The Start menu opens with "Change Start menu..."; its entries follow when the menu is built.
#[test]
fn the_start_menu_starts_with_its_window_and_configuration_has_the_own_commands() {
    assert_eq!(MENUS[place("start")].slots, [Entry("start_menu.manager")]);
    assert!(
        MENUS[place("configuration")]
            .slots
            .contains(&Entry("usercmd.manager"))
    );
}

/// RC-130-103: the easy view has five menus of at most ten entries; each ends with the command
/// palette, and nothing is there that the full menus lack.
#[test]
fn the_easy_menus_are_short_and_end_with_all_commands() {
    let entries = |slots: &'static [Slot]| -> Vec<Slot> {
        let mut all = Slot::all(slots);
        all.retain(|slot| *slot != Separator);
        all
    };
    let full: Vec<Slot> = MENUS.iter().flat_map(|menu| entries(menu.slots)).collect();
    let ids: Vec<&str> = EASY_MENUS.iter().map(|menu| menu.id).collect();
    assert_eq!(ids, ["file", "edit", "net", "view", "help"]);
    for menu in EASY_MENUS {
        let shown = menu.slots.iter().filter(|slot| **slot != Separator);
        assert!(shown.count() <= 10, "{}", menu.id);
        assert_eq!(menu.slots.last(), Some(&ALL_COMMANDS), "{}", menu.id);
        for slot in entries(menu.slots) {
            assert!(
                slot == ALL_COMMANDS || matches!(slot, Submenu(..)) || full.contains(&slot),
                "{slot:?}"
            );
        }
    }
    assert_eq!(menus(true).len(), 5);
    assert_eq!(menus(false).len(), MENUS.len());
}
