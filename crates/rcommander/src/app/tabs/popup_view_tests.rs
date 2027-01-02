use iced::Size;
use rc_engine::{PanelId, TabId};

use super::*;
use crate::app::tabs::popup::row;

/// Over the panel's half of the window, never wider than it nor past its lower edge.
#[test]
fn a_popup_stands_over_its_panels_half() {
    let wide = Size::new(1200.0, 800.0);
    let (left, size) = place(PanelId::Left, wide);
    assert_eq!((left.x, left.y), (16.0, 92.0));
    assert_eq!(size, Size::new(420.0, 440.0));
    assert_eq!(place(PanelId::Right, wide).0.x, 600.0);
    let (_, small) = place(PanelId::Left, Size::new(632.0, 400.0));
    assert_eq!(small, Size::new(300.0, 292.0));
}

/// What has no room loses its middle: a path keeps its start and its end, and a tab's path gets
/// two thirds of the row.
#[test]
fn long_paths_are_shortened_in_the_middle() {
    let long = format!("/start/{}/end", "folder/".repeat(30));
    let path = row(long.clone(), 0, None);
    let (label, detail) = words(Kind::History, &path, 380.0);
    assert!(
        label.starts_with("/start") && label.ends_with("end"),
        "{label}"
    );
    assert!(label.len() < long.len() && detail.is_empty());
    let tab = PopupRow {
        detail: long,
        ..row("a title that is much longer than its share".into(), 0, None)
    };
    let (label, detail) = words(Kind::Tabs, &tab, 380.0);
    assert!(detail.starts_with("/start") && detail.ends_with("end"));
    assert!(detail.len() > label.len(), "{label} | {detail}");
    let short = row("docs".into(), 0, None);
    assert_eq!(words(Kind::Tab, &short, 380.0).0, "docs");
}

/// At an end of the list of tabs Ctrl+Up and Ctrl+Down still belong to it: they move nothing, the
/// keyboard neither.
#[test]
fn the_keys_of_a_tabs_row() {
    let of = |id| row(String::new(), 0, Some(PopupAction::SelectTab(TabId(id))));
    let popup = Popup::new(PanelId::Left, Kind::Tabs, vec![of(1), of(2)]);
    let to = |index: usize| {
        let keys = keys(&popup, index, &popup.rows[index]);
        let rows = keys.into_iter().filter_map(|(_, message)| match message {
            Message::Tabs(TabsMessage::Shift(_, _, to)) => Some(to),
            _ => None,
        });
        rows.collect::<Vec<_>>()
    };
    assert_eq!(to(0), [0, 1]);
    assert_eq!(to(1), [0, 1]);
    for (key, _) in keys(&popup, 0, &popup.rows[0]) {
        assert!(key.parse::<Chord>().is_ok(), "{key}");
    }
}
