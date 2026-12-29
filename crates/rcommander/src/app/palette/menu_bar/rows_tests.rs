use super::*;

fn entry(id: &'static str) -> BarItem {
    BarItem::Entry {
        id,
        text: id.to_owned(),
    }
}

fn submenu(text: &str, items: Vec<BarItem>) -> BarItem {
    BarItem::Submenu {
        text: text.to_owned(),
        items,
    }
}

fn numbers(items: &[BarItem], opened: Option<usize>) -> Vec<(usize, usize, bool)> {
    lines(items, opened)
        .iter()
        .map(|line| (line.number, line.depth, line.open))
        .collect()
}

/// A closed submenu is its title; opened, its items stand under it, one deeper, and no line
/// changes its number. One in it keeps the one round it open.
#[test]
fn a_submenu_opens_in_place_and_every_line_keeps_its_number() {
    let items = [
        entry("a"),
        submenu("s", vec![entry("b"), submenu("t", vec![entry("c")])]),
        BarItem::Separator,
        submenu("u", vec![entry("d")]),
    ];
    let shut = [(0, 0, false), (1, 0, false), (5, 0, false), (6, 0, false)];
    assert_eq!(numbers(&items, None), shut);
    assert_eq!(
        numbers(&items, Some(1)),
        [
            (0, 0, false),
            (1, 0, true),
            (2, 1, false),
            (3, 1, false),
            (5, 0, false),
            (6, 0, false)
        ]
    );
    let deep = numbers(&items, Some(3));
    assert!(deep.contains(&(1, 0, true)) && deep.contains(&(4, 2, false)));
    assert!(!deep.contains(&(7, 1, false)), "the other one is closed");
    assert_eq!(numbers(&items, Some(99)), shut, "no such line");
}

#[test]
fn the_keys_stop_at_entries_and_submenus_with_items() {
    let items = [
        entry("a"),
        BarItem::Separator,
        submenu("empty", Vec::new()),
        submenu("s", vec![entry("b")]),
    ];
    let stops: Vec<bool> = lines(&items, None).iter().map(Line::stops).collect();
    assert_eq!(stops, [true, false, false, true]);
}
