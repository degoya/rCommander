use iced::{Point, Rectangle, Size};
use rc_engine::BarPlace;

use super::{BarMenu, Entry, Item, entries, spot};
use crate::app::button_bar::BarSettings;

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rectangle {
    Rectangle::new(Point::new(x, y), Size::new(width, height))
}

/// RC-110-15: a button's menu offers Change, Delete and Insert before the bar's entries; beside
/// the buttons and in the vertical bar the bar's entries are the same; Symbol size lists Total
/// Commander's sizes and Other....
#[test]
fn the_entries_depend_on_where_the_menu_opens() {
    let bar_entries = [Entry::EditBar, Entry::IconSize, Entry::Flat, Entry::Hide];
    let on_button = entries(true);
    assert_eq!(
        &on_button[..3],
        [Entry::Change, Entry::Delete, Entry::Insert]
    );
    assert_eq!(&on_button[3..], bar_entries);
    assert_eq!(entries(false), bar_entries, "beside the buttons");
    let settings = BarSettings::default();
    let items = |place, button| BarMenu::new(place, 1, button).items(&settings);
    let horizontal = items(BarPlace::Horizontal, None);
    let vertical = items(BarPlace::Vertical, None);
    let kinds = |items: &[Item]| items.iter().map(|item| item.entry).collect::<Vec<_>>();
    assert_eq!(kinds(&horizontal), kinds(&vertical), "the vertical bar's");
    let find = |items: &[Item], entry| {
        let found = items.iter().find(|item| item.entry == entry);
        found.cloned().expect("there")
    };
    assert_ne!(
        find(&horizontal, Entry::Hide).label,
        find(&vertical, Entry::Hide).label,
        "each hides its own bar"
    );
    assert_eq!(kinds(&items(BarPlace::Vertical, Some(0))), on_button);
    assert!(horizontal.iter().all(|item| !item.label.is_empty()));
    assert_eq!(
        kinds(&find(&horizontal, Entry::IconSize).inside),
        [
            Entry::Size(16),
            Entry::Size(24),
            Entry::Size(32),
            Entry::Size(48),
            Entry::OtherSize
        ]
    );
}

/// The check marks follow the settings: flat buttons, the size in force, Other... for a size
/// the menu does not list.
#[test]
fn the_marks_follow_the_settings() {
    let checked = |settings: &BarSettings| {
        BarMenu::new(BarPlace::Horizontal, 1, Some(0))
            .items(settings)
            .into_iter()
            .flat_map(|item| [vec![item.clone()], item.inside].concat())
            .filter(|item| item.checked == Some(true))
            .map(|item| item.entry)
            .collect::<Vec<_>>()
    };
    let standard = BarSettings::default();
    assert_eq!(checked(&standard), [Entry::Size(24)], "framed at first");
    let flat = BarSettings {
        flat: true,
        icon_size: 40,
        ..BarSettings::default()
    };
    assert_eq!(checked(&flat), [Entry::OtherSize, Entry::Flat]);
}

/// Under the button above the panels, beside it between them, at the bar's start for a click
/// beside the buttons; never past the bar's end.
#[test]
fn the_menu_stands_by_its_button_inside_the_bar() {
    let bar = rect(0.0, 30.0, 1000.0, 36.0);
    let button = rect(100.0, 32.0, 32.0, 32.0);
    assert_eq!(
        spot(BarPlace::Horizontal, bar, Some(button)),
        Point::new(100.0, 66.0)
    );
    assert_eq!(spot(BarPlace::Horizontal, bar, None), Point::new(8.0, 68.0));
    let far = rect(990.0, 32.0, 32.0, 32.0);
    let at = spot(BarPlace::Horizontal, bar, Some(far));
    assert!(
        at.x + crate::app::popup::WIDTH <= bar.x + bar.width,
        "{at:?}"
    );
    let vertical = rect(500.0, 60.0, 36.0, 600.0);
    let button = rect(502.0, 100.0, 32.0, 32.0);
    assert_eq!(
        spot(BarPlace::Vertical, vertical, Some(button)),
        Point::new(538.0, 100.0)
    );
    let low = rect(502.0, 640.0, 32.0, 32.0);
    let at = spot(BarPlace::Vertical, vertical, Some(low));
    assert!(at.y < 640.0, "lifted to stay in the bar: {at:?}");
    assert!(at.y >= vertical.y);
}
