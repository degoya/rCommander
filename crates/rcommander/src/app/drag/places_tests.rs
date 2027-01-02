//! What the system's sign says over each panel.

use rc_engine::PanelId;

use super::*;
use crate::app::harness::Harness;

const LEFT: f32 = 0.2;
const RIGHT: f32 = 0.8;
const DOWN: f32 = 0.5;

/// The panels between a tenth and nine tenths of the window's height, a bar between them.
fn drawn() {
    let window = Rectangle {
        width: 1000.0,
        height: 800.0,
        ..NOWHERE
    };
    let panel = |x| Rectangle {
        x,
        y: 80.0,
        width: 480.0,
        height: 640.0,
    };
    *AREA.lock_or_recover("test") = (window, [panel(0.0), panel(520.0)]);
}

/// What `sign` says, and whether the files go anywhere.
fn says(sign: Option<Sign>) -> Option<(String, bool)> {
    sign.map(|sign| (sign.text, sign.goes))
}

fn goes(folder: &str, moves: bool) -> Option<(String, bool)> {
    let does = if moves { "Move" } else { "Copy" };
    Some((format!("{does} to {folder}"), true))
}

#[tokio::test]
async fn each_panel_names_its_folder_and_the_own_one_says_nothing_happens() {
    let (root, mut harness) = Harness::temp().await;
    let folder = middle(&root.path().display().to_string());
    drawn();
    harness.app.leave_places();
    let places = super::places().expect("left");
    assert_eq!(says(places.sign(LEFT, DOWN, false)), goes(&folder, false));
    assert_eq!(says(places.sign(RIGHT, DOWN, true)), goes(&folder, true));

    assert_eq!(places.sign(RIGHT, 0.05, true), None, "over a bar");
    assert_eq!(places.sign(0.51, DOWN, true), None, "over the one between");

    let own = Places {
        from: Some(PanelId::Left),
        ..places.clone()
    };
    let nothing = (t!("drag.sign_nothing").to_owned(), false);
    assert_eq!(says(own.sign(LEFT, DOWN, true)), Some(nothing));
    assert_eq!(says(own.sign(RIGHT, DOWN, true)), goes(&folder, true));

    // A terminal takes the files in a way of its own.
    harness.app.pane_mut(PanelId::Right).state.view = PanelView::Terminal;
    harness.app.leave_places();
    let places = super::places().expect("left");
    assert_eq!(places.sign(RIGHT, DOWN, false), None);
}

#[test]
fn a_long_folder_loses_its_middle() {
    assert_eq!(middle("D:\\Bilder"), "D:\\Bilder");
    let long = middle(&"x".repeat(400));
    assert_eq!(long.chars().count(), MAX_FOLDER);
}
