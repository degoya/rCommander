use iced::{Element, Length, Point, Size, widget::column};

use super::{Columns, GAP, PADDING, ROW_PADDING, inside, measured, pinned};
use crate::{
    app::{Message, harness::laid_out, popup},
    theme::{self, ellipsis::ELLIPSIS, fit::line},
};

/// Entries of the connection tree's, the queue's and the file list's menu that ran into each
/// other or past the card in a fixed width.
const ENTRIES: [(&str, &str); 4] = [
    ("Afficher dans la barre des lecteurs", "Space"),
    ("Verificar sumas de verificaci\u{f3}n", "Ctrl+Shift+F10"),
    ("Nach NAS & Sicherung der Bilder verschieben", ""),
    ("F2", "Ctrl+Shift+Alt+NumSubtract"),
];

fn menu(width: f32) -> Element<'static, Message> {
    let tokens = theme::tokens(false);
    let columns = Columns::of(ENTRIES).within(width);
    let rows = ENTRIES.map(|(label, key)| {
        let words = columns.row(label, line(label), key, None, tokens);
        popup::face(words, false, tokens).into()
    });
    popup::card(column(rows), width, tokens).into()
}

/// The tests measure with whatever font the machine has; without one they would hold nothing.
#[test]
fn the_machine_has_a_font() {
    assert!(measured("Mark") > 10.0, "no font to measure with");
    assert!(measured("Mark all") > measured("Mark"));
    assert_eq!(measured(""), 0.0);
}

/// The widest label, the gap and the widest key, wherever they stand; no room for keys without
/// any.
#[test]
fn a_menu_is_as_wide_as_its_widest_label_and_its_widest_key() {
    let label = measured(ENTRIES[2].0);
    let key = measured(ENTRIES[3].1);
    let frame = 2.0 * (PADDING + ROW_PADDING);
    let width = Columns::of(ENTRIES).width();
    let least = label + GAP + key + frame;
    assert!((least..least + 3.0).contains(&width), "{width} for {least}");
    let without = Columns::of([(ENTRIES[2].0, "")]).width();
    let least = label + frame;
    assert!(
        (least..least + 2.0).contains(&without),
        "{without} for {least}"
    );
}

#[test]
fn in_its_own_width_no_label_is_shortened() {
    let columns = Columns::of(ENTRIES);
    let columns = columns.within(columns.width());
    for (label, _) in ENTRIES {
        assert_eq!(columns.shortened(label), None, "{label}");
    }
}

/// Where the card is cut, only the labels too long for their column get an ellipsis, at the end.
#[test]
fn a_narrow_card_shortens_the_long_labels() {
    let columns = Columns::of(ENTRIES);
    let columns = columns.within(columns.width() - 40.0);
    let long = columns.shortened(ENTRIES[2].0).expect("too long");
    assert!(long.ends_with(ELLIPSIS), "{long}");
    assert!(long.starts_with("Nach NAS"), "{long}");
    assert_eq!(columns.shortened("F2"), None);
}

#[test]
fn a_card_moves_left_before_it_is_cut() {
    assert_eq!(inside(50.0, 300.0, 1000.0), (50.0, 300.0));
    assert_eq!(inside(900.0, 300.0, 1000.0), (700.0, 300.0));
    assert_eq!(inside(f32::INFINITY, 300.0, 1000.0), (700.0, 300.0));
    assert_eq!(inside(50.0, 300.0, 200.0), (0.0, 200.0));
}

/// Laid out: in the card's own width and in one far too narrow every key is whole and at the
/// right edge, every label ends before it, and the card is inside its area.
#[tokio::test]
async fn labels_and_keys_never_overlap() {
    let own = Columns::of(ENTRIES).width();
    for area in [1000.0, own, 260.0] {
        let placed = pinned(Point::new(900.0, 10.0), own, menu);
        let node = laid_out(placed, Size::new(area, 400.0)).await;
        // The area, the pin, the card, its entries.
        let card = &node.children()[0].children()[0];
        let bounds = card.bounds();
        assert_eq!(bounds.width, own.min(area), "{area}");
        assert_eq!(bounds.x, area - bounds.width, "{area}");
        let entries = card.children()[0].children();
        assert_eq!(entries.len(), ENTRIES.len());
        for (entry, (text, key)) in entries.iter().zip(ENTRIES) {
            let words = &entry.children()[0];
            let label = words.children()[0].bounds();
            let end = words.bounds().width - ROW_PADDING;
            let Some(shown) = words.children().get(1).map(|key| key.bounds()) else {
                assert!(key.is_empty(), "{text}: its key is drawn");
                continue;
            };
            assert!(shown.width + 0.5 >= measured(key), "{key} in {area}");
            assert!((shown.x + shown.width - end).abs() < 0.5, "{key} in {area}");
            assert!(label.x + label.width <= shown.x, "{text} in {area}");
            if area >= own {
                assert!(label.width + 0.5 >= measured(text), "{text} in {area}");
            }
        }
    }
}

/// An entry fills the card, so its whole width is hovered and clicked.
#[test]
fn an_entry_is_as_wide_as_the_card() {
    let tokens = theme::tokens(false);
    let words = Columns::of(ENTRIES).row("F2", line("F2"), "F2", None, tokens);
    let face: Element<'_, Message> = popup::face(words, false, tokens).into();
    assert_eq!(face.as_widget().size().width, Length::Fill);
}
