use rc_engine::{BarButton, BarItem, BarPlace, BarSpec, ButtonAction, Chord, CommandRef};

use super::{MenuKind, OpenMenu, item_rows, walk};
use crate::app::popup::Key;

fn button() -> BarItem {
    BarItem::Button(BarButton {
        action: ButtonAction::Command(CommandRef::default()),
        icon: None,
        tooltip: String::new(),
    })
}

#[test]
fn a_menu_lists_the_items_from_its_first_and_passes_separators() {
    let spec = BarSpec {
        items: vec![button(), BarItem::Separator, button(), button()],
        ..BarSpec::default()
    };
    let rows = item_rows(&spec, 1);
    assert_eq!(rows, [1, 2, 3], "the overflow from the first hidden one");
    let key = |cursor: usize, keys: &str| {
        let chord: Chord = keys.parse().expect("a chord");
        walk(&spec, 0, cursor, &chord)
    };
    assert_eq!(key(0, "ArrowDown"), (Key::Stay, 2), "past the separator");
    assert_eq!(key(2, "ArrowUp"), (Key::Stay, 0));
    assert_eq!(key(2, "Enter"), (Key::Take(2), 2));
    assert_eq!(key(0, "End"), (Key::Stay, 3));
    assert_eq!(key(3, "Home"), (Key::Stay, 0));
    assert_eq!(key(3, "F5"), (Key::Pass, 3));
    let overflow = |cursor: usize, keys: &str| {
        let chord: Chord = keys.parse().expect("a chord");
        walk(&spec, 1, cursor, &chord)
    };
    assert_eq!(
        overflow(2, "ArrowUp"),
        (Key::Stay, 3),
        "the separator passed"
    );
    assert_eq!(overflow(3, "Space"), (Key::Take(3), 3));
}

/// The arrows wrap at the menu's end (RC-120-30).
#[test]
fn the_arrows_wrap_at_the_menu_s_end() {
    let spec = BarSpec {
        items: vec![button(), BarItem::Separator, button(), button()],
        ..BarSpec::default()
    };
    let key = |cursor: usize, keys: &str| {
        let chord: Chord = keys.parse().expect("a chord");
        walk(&spec, 0, cursor, &chord)
    };
    assert_eq!(
        key(3, "ArrowDown"),
        (Key::Stay, 0),
        "the last goes to the first"
    );
    assert_eq!(
        key(0, "ArrowUp"),
        (Key::Stay, 3),
        "the first goes to the last"
    );
}

#[test]
fn a_menu_opens_unanchored_until_its_button_is_measured() {
    let mut menu = OpenMenu::new(MenuKind::Items { bar: 1, from: 0 }, BarPlace::Horizontal, 0);
    assert!(menu.under.is_none());
    menu.anchor(None);
    assert!(menu.under.is_some(), "under the bar's start without bounds");
    assert_eq!(menu.kind.bar(), 1);
}
