//! The mouse on the panels as the window draws them: what a click, the wheel and a drag at an edge
//! do, through rCubes' lists and back to the panels.

use iced::{
    Point,
    mouse::{Button, Event, ScrollDelta},
};
use rc_engine::PanelId;
use tempfile::TempDir;

use super::Column;
use crate::{
    app::{
        context_menu::list_id,
        harness::{Harness, Window},
    },
    i18n::t,
};

const VIEWS: [&str; 3] = ["Ctrl+F2", "Ctrl+F1", "Ctrl+Shift+F1"];

/// A folder of `count` files in the left panel, drawn in the view `view` changes to.
async fn opened(count: usize, view: &str) -> (TempDir, Harness, Window) {
    let root = tempfile::tempdir().expect("temp dir");
    std::fs::create_dir(root.path().join("a-folder")).expect("mkdir");
    for at in 0..count {
        std::fs::write(root.path().join(format!("f{at:03}.txt")), b"x").expect("write");
    }
    let mut harness = Harness::headless(root.path()).await;
    harness.press(view).await;
    let mut window = Window::new().await;
    // Two frames: the list tells its room, and the panel lays itself out for it.
    for _ in 0..2 {
        window.point(&mut harness, Point::ORIGIN).await;
    }
    (root, harness, window)
}

/// The middle of a file's row or tile in the left panel.
async fn file(window: &mut Window, harness: &mut Harness, name: &str) -> Point {
    window.place(harness, name, 0.0).await.center()
}

fn cursor(harness: &Harness) -> usize {
    harness.app.pane(PanelId::Left).cursor_row()
}

#[tokio::test]
async fn a_click_puts_the_cursor_there_and_a_double_click_opens_in_every_view() {
    for view in VIEWS {
        let (_root, mut harness, mut window) = opened(3, view).await;
        let at = file(&mut window, &mut harness, "f001.txt").await;
        window.button(&mut harness, at, true).await;
        window.button(&mut harness, at, false).await;
        assert_eq!(cursor(&harness), 3, "{view}: below .. and the folder");

        let at = file(&mut window, &mut harness, "a-folder").await;
        for down in [true, false, true, false] {
            window.button(&mut harness, at, down).await;
        }
        harness.settle().await;
        let path = harness.app.pane(PanelId::Left).state.path.path.clone();
        assert!(path.ends_with("a-folder"), "{view}: {path:?}");
    }
}

#[tokio::test]
async fn a_right_click_on_a_file_and_one_beside_the_files_open_their_menus() {
    for view in VIEWS {
        let (_root, mut harness, mut window) = opened(3, view).await;
        let at = file(&mut window, &mut harness, "f001.txt").await;
        let right = Event::ButtonPressed(Button::Right);
        window.mouse(&mut harness, at, right).await;
        assert!(harness.app.context_menu.is_some(), "{view}: on a file");
        assert_eq!(cursor(&harness), 3, "{view}");

        let (_root, mut harness, mut window) = opened(3, view).await;
        let beside = Point::new(500.0, 600.0);
        window.mouse(&mut harness, beside, right).await;
        assert!(harness.app.context_menu.is_some(), "{view}: beside them");
    }
}

#[tokio::test]
async fn the_wheel_scrolls_and_the_cursor_stays() {
    for view in VIEWS {
        let (_root, mut harness, mut window) = opened(400, view).await;
        let notch = Event::WheelScrolled {
            delta: ScrollDelta::Lines { x: 0.0, y: -1.0 },
        };
        assert_eq!(harness.app.pane(PanelId::Left).top(), 0);
        let taken = window
            .mouse(&mut harness, Point::new(200.0, 400.0), notch)
            .await;
        assert!(taken, "{view}");
        assert!(harness.app.pane(PanelId::Left).top() > 0, "{view}");
        assert_eq!(cursor(&harness), 0, "{view}");
    }
}

/// The gap left of a title narrows its column to the right and widens it to the left.
#[tokio::test]
async fn a_column_is_dragged_at_the_gap_before_its_title() {
    let (_root, mut harness, mut window) = opened(3, "Ctrl+F2").await;
    let width = |harness: &Harness| harness.app.resize.columns.get(Column::Date);
    let before = width(&harness).expect("a width");
    let title = window.place(&mut harness, t!("column.date"), 0.0).await;
    let grip = Point::new(title.x - 4.0, title.center_y());
    window.button(&mut harness, grip, true).await;
    let to = Point::new(grip.x - 30.0, grip.y);
    window.button(&mut harness, to, false).await;
    let after = width(&harness).expect("a width");
    assert!((after - before - 30.0).abs() < 1.5, "{before} to {after}");
}

#[tokio::test]
async fn the_divider_follows_the_pointer_and_a_double_click_brings_the_middle_back() {
    let (_root, mut harness, mut window) = opened(3, "Ctrl+F2").await;
    let share = |harness: &Harness| harness.app.resize.left_share();
    assert_eq!(share(&harness), 500);
    // The window's middle, below the drives.
    let grip = Point::new(600.0, 400.0);
    window.button(&mut harness, grip, true).await;
    window.point(&mut harness, Point::new(720.0, 400.0)).await;
    let wide = share(&harness);
    assert!((599..=603).contains(&wide), "{wide}");
    window
        .button(&mut harness, Point::new(720.0, 400.0), false)
        .await;
    let grip = Point::new(720.0, 400.0);
    for down in [true, false, true, false] {
        window.button(&mut harness, grip, down).await;
    }
    assert_eq!(share(&harness), 500);
}

/// The context menu opens where the rows are: the list is found by its id in every view.
#[tokio::test]
async fn the_list_is_found_by_its_id_in_every_view() {
    for view in VIEWS {
        let (_root, mut harness, mut window) = opened(3, view).await;
        let list = window.bounds(&harness, list_id(PanelId::Left));
        let list = list.unwrap_or_else(|| panic!("{view}"));
        let at = file(&mut window, &mut harness, "f001.txt").await;
        assert!(list.contains(at), "{view}: {list:?} {at:?}");
    }
}
