//! The drawn bar's menus laid out as the window lays them out (RC-120-66), in every language
//! with the standard keys. The widths are the machine's font's, so nothing here names a pixel of
//! a text. Not on macOS, which draws no bar.
#![cfg(not(target_os = "macos"))]

use std::collections::HashMap;

use iced::{Length, Rectangle, Size, Vector, advanced::layout::Node, widget::Space};
use rc_engine::Keymap;

use super::{
    super::{
        MENUS, Slot, build,
        drawn::OpenMenu,
        rows::{Line, lines},
    },
    WINDOW_PADDING, with_menu,
};
use crate::{
    app::{
        App,
        harness::{Harness, laid_out},
        palette::{entries, reach},
        popup::columns::measured,
    },
    platform::menu_bar::{BarItem, BarMenu},
    theme::{self, mnemonic::Label},
};

const CATALOGUES: [(&str, &str); 4] = [
    ("en", include_str!("../../../../locales/en.json")),
    ("de", include_str!("../../../../locales/de.json")),
    ("fr", include_str!("../../../../locales/fr.json")),
    ("es", include_str!("../../../../locales/es.json")),
];

/// The window at 100 %, and what is left of one 1366 wide when Windows' text size is at its
/// most, 225 %: the menus' font has one size, and the whole interface is scaled
/// (`theme::access`), so the largest text is the smallest window.
const WINDOWS: [Size; 2] = [Size::new(1600.0, 1000.0), Size::new(1366.0 / 2.25, 800.0)];

/// Rounding between a text's width and its box.
const ROUNDING: f32 = 0.5;

/// Every menu with the standard keys and the words of `catalogue`. The language of a test run is
/// English, so the words are put in by hand.
fn menus(catalogue: &str) -> Vec<BarMenu> {
    let words: HashMap<String, String> = serde_json::from_str(catalogue).expect("a catalogue");
    let keymap = Keymap::standard();
    let mut menus = build(MENUS, &keymap, &entries(&keymap, &reach::standard(), true));
    assert_eq!(menus.len(), MENUS.len(), "every menu is built");
    for (menu, spec) in menus.iter_mut().zip(MENUS.iter()) {
        menu.title = words[&format!("menubar.title.{}", spec.id)].clone();
        reword(&mut menu.items, spec.slots, &words);
        // A second line tells the entries' column from the boxes round it.
        if menu.items.len() == 1 {
            menu.items.push(BarItem::Separator);
        }
    }
    menus
}

/// Gives `items`, made from `slots`, the texts of `words`.
fn reword(items: &mut [BarItem], slots: &[Slot], words: &HashMap<String, String>) {
    let mut submenus = slots.iter().filter_map(|slot| match slot {
        Slot::Submenu(id, slots) => Some((*id, *slots)),
        _ => None,
    });
    for item in items {
        match item {
            BarItem::Entry { id, text } => {
                let label = &words[&format!("menubar.{id}")];
                *text = match text.split_once('\t') {
                    Some((_, key)) => format!("{label}\t{key}"),
                    None => label.clone(),
                };
            }
            BarItem::Submenu { text, items } => {
                let (id, slots) = submenus.next().expect("its slot");
                *text = words[&format!("menubar.sub.{id}")].clone();
                reword(items, slots, words);
            }
            BarItem::Separator => {}
        }
    }
}

/// The menu `open` as it opens, and with each of its submenus open.
fn openings(menus: &[BarMenu], open: usize) -> Vec<OpenMenu> {
    let shut = OpenMenu::new(open, None);
    let submenus = lines(&menus[open].items, None)
        .into_iter()
        .filter(|line| matches!(line.item, BarItem::Submenu { .. }))
        .map(|line| OpenMenu {
            opened: Some(line.number),
            ..shut
        });
    std::iter::once(shut).chain(submenus).collect()
}

/// The lines `open` shows.
fn shown(menus: &[BarMenu], open: OpenMenu) -> Vec<Line<'_>> {
    lines(&menus[open.menu].items, open.opened)
}

/// A laid-out box with its place in the window.
struct Placed {
    bounds: Rectangle,
    children: Vec<Placed>,
}

fn placed(node: &Node, origin: Vector) -> Placed {
    let bounds = node.bounds() + origin;
    let inner = Vector::new(bounds.x, bounds.y);
    let children = node.children();
    Placed {
        bounds,
        children: children.iter().map(|child| placed(child, inner)).collect(),
    }
}

/// The open menu laid out: its title's place and its card.
struct Drawn {
    title: Rectangle,
    card: Placed,
}

/// The menu `open` of `menus` in a window of `size`.
async fn drawn(app: &mut App, menus: &[BarMenu], open: OpenMenu, size: Size) -> Drawn {
    let bar = &mut app.dialog_windows.menu_bar;
    bar.shown = Some(true);
    bar.menus = menus.to_vec();
    bar.open = Some(open);
    let base = Space::new().width(Length::Fill).height(Length::Fill);
    let window = with_menu(app, base.into(), theme::tokens(false));
    let window = placed(&laid_out(window, size).await, Vector::ZERO);
    // The layer over the base; in it the titles and what the card stands in.
    let mut layer = window.children.into_iter().nth(1).expect("the layer");
    let mut lines = layer.children.remove(0).children;
    let mut card = lines.pop().expect("the card's line");
    let titles = lines.pop().expect("the titles");
    let count = shown(menus, open).len();
    while card.children.len() != 1 || card.children[0].children.len() != count {
        card = card.children.pop().expect("the card");
    }
    Drawn {
        title: titles.children[open.menu].bounds,
        card,
    }
}

/// Every entry of `menu` in `card`: the label ends before its key, the key is whole and ends at
/// the keys' common edge, both are inside the card; with `whole` the label has the room it needs.
fn assert_readable(card: &Placed, lines: &[Line<'_>], whole: bool, at: &str) {
    let edge = card.bounds.x + card.bounds.width;
    let mut key_edges = Vec::new();
    for (line, entry) in lines.iter().zip(&card.children[0].children) {
        let (BarItem::Entry { text, .. } | BarItem::Submenu { text, .. }) = line.item else {
            continue;
        };
        let at = format!("{at}: {text:?}");
        let (label, key) = text.split_once('\t').unwrap_or((text, ""));
        let words = &entry.children[0].children;
        let shown = words[0].bounds;
        assert!(shown.x >= card.bounds.x, "{at}");
        assert!(shown.x + shown.width <= edge, "{at}");
        if whole {
            let needed = measured(&Label::parse(label).text);
            assert!(needed > 0.0, "{at}: no font to measure with");
            assert!(
                needed <= shown.width + ROUNDING,
                "{at}: {needed} in {}",
                shown.width
            );
        }
        if key.is_empty() {
            continue;
        }
        let key_box = words[1].bounds;
        assert!(shown.x + shown.width <= key_box.x + ROUNDING, "{at}");
        assert!(measured(key) <= key_box.width + ROUNDING, "{at}");
        assert!(key_box.x + key_box.width <= edge, "{at}");
        key_edges.push(key_box.x + key_box.width);
    }
    for pair in key_edges.windows(2) {
        assert!((pair[0] - pair[1]).abs() < ROUNDING, "{at}: one edge");
    }
}

/// The owner's screenshot of 0.40.0: "Alle Markierungen aufheben" ran into its Ctrl+NumSubtract.
#[tokio::test]
async fn the_german_mark_menu_keeps_labels_and_keys_apart() {
    let (_root, mut harness) = Harness::temp().await;
    let menus = menus(CATALOGUES[1].1);
    let mark = MENUS
        .iter()
        .position(|menu| menu.id == "mark")
        .expect("the Mark menu");
    let open = OpenMenu::new(mark, None);
    let drawn = drawn(&mut harness.app, &menus, open, WINDOWS[0]).await;
    assert_readable(&drawn.card, &shown(&menus, open), true, "de mark");
}

/// Every menu in every language, at 100 % and at the largest text: labels and keys apart, the
/// labels whole, the card inside the window - under its title where there is room.
#[tokio::test]
async fn every_menu_is_readable_in_every_language() {
    let (_root, mut harness) = Harness::temp().await;
    for (language, catalogue) in CATALOGUES {
        let menus = menus(catalogue);
        let every = (0..menus.len()).flat_map(|menu| openings(&menus, menu));
        for open in every {
            for size in WINDOWS {
                let title = &menus[open.menu].title;
                let at = format!("{language} {title} {:?} in {}", open.opened, size.width);
                let drawn = drawn(&mut harness.app, &menus, open, size).await;
                assert_readable(&drawn.card, &shown(&menus, open), true, &at);
                let card = drawn.card.bounds;
                let end = size.width - WINDOW_PADDING;
                assert!(card.x >= WINDOW_PADDING, "{at}");
                assert!(card.x + card.width <= end + ROUNDING, "{at}");
                let moved = drawn.title.x + card.width > end;
                assert!(
                    moved || (card.x - drawn.title.x).abs() < ROUNDING,
                    "{at}: {} under {}",
                    card.x,
                    drawn.title.x
                );
            }
        }
    }
}

/// The last menu in a window its title ends at: the card moves left and keeps its width. In a
/// window narrower than the card it fills the window, the labels are cut, the keys are not.
#[tokio::test]
async fn at_the_right_edge_a_menu_moves_and_in_a_narrow_window_it_is_cut() {
    let (_root, mut harness) = Harness::temp().await;
    for (language, catalogue) in CATALOGUES {
        let menus = menus(catalogue);
        let last = OpenMenu::new(menus.len() - 1, None);
        let roomy = drawn(&mut harness.app, &menus, last, WINDOWS[0]).await;
        let title_end = roomy.title.x + roomy.title.width;
        let edge = Size::new(title_end + WINDOW_PADDING, 800.0);
        let moved = drawn(&mut harness.app, &menus, last, edge).await;
        assert_eq!(moved.card.bounds.width, roomy.card.bounds.width);
        assert!(moved.card.bounds.x < roomy.card.bounds.x, "{language}");
        let end = moved.card.bounds.x + moved.card.bounds.width;
        assert!((end - title_end).abs() < ROUNDING, "{language}: {end}");
        assert_readable(&moved.card, &shown(&menus, last), true, language);

        for open in (0..menus.len()).flat_map(|menu| openings(&menus, menu)) {
            let narrow = drawn(&mut harness.app, &menus, open, Size::new(220.0, 800.0)).await;
            let card = narrow.card.bounds;
            assert!(card.x >= WINDOW_PADDING, "{language}");
            assert!(card.x + card.width <= 220.0 - WINDOW_PADDING + ROUNDING);
            assert_readable(&narrow.card, &shown(&menus, open), false, language);
        }
    }
}
