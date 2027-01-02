use iced::{Size, advanced::layout};
use rc_engine::PanelId;
use tempfile::TempDir;

use crate::{
    app::{
        Message,
        harness::{Harness, Spacing, laid_out},
    },
    theme::{self, ROW_HEIGHT},
};

fn folder() -> TempDir {
    let names: Vec<String> = (0..40).map(|i| format!("f{i:02}.txt")).collect();
    let entries: Vec<(&str, &str)> = names.iter().map(|name| (name.as_str(), "x")).collect();
    crate::app::harness::tree(&entries)
}

/// Whether the `children` are one column of boxes: one left edge, each under the one before.
fn stacked(children: &[layout::Node]) -> bool {
    children.windows(2).all(|pair| {
        let (above, below) = (pair[0].bounds(), pair[1].bounds());
        above.x == below.x && above.y + above.height == below.y
    })
}

/// The first node whose first `count` children are stacked: the list, whose children are its rows.
fn rows_of(node: &layout::Node, count: usize) -> Option<&[layout::Node]> {
    let first = node.children().get(..count).filter(|rows| stacked(rows));
    first.or_else(|| {
        let mut inner = node.children().iter();
        inner.find_map(|child| rows_of(child, count))
    })
}

/// The left panel's files with room for rows of this `size`: laid out below their head, if any, as
/// the window does once the pane knows the room.
async fn drawn(harness: &mut Harness, size: Size) -> layout::Node {
    harness.send(Message::Viewport(PanelId::Left, size)).await;
    let tokens = theme::tokens(false);
    let list = harness.app.file_list(PanelId::Left, tokens);
    // Much more than the head and the list's padding take.
    laid_out(list, Size::new(size.width, size.height + 60.0)).await
}

/// The heights of the rows of a page of the left panel, and how many the panel counts on one.
async fn page(harness: &mut Harness, size: Size) -> (Vec<f32>, usize) {
    let node = drawn(harness, size).await;
    let page = harness.app.pane(PanelId::Left).page_rows();
    let rows = rows_of(&node, page).expect("the rows are in the list");
    (rows.iter().map(|row| row.size().height).collect(), page)
}

#[tokio::test]
async fn rows_without_spacing_are_as_high_as_before() {
    let _off = Spacing::of(0.0);
    let root = folder();
    let mut harness = Harness::headless(root.path()).await;
    let (heights, page) = page(&mut harness, Size::new(400.0, 10.0 * ROW_HEIGHT)).await;
    assert_eq!(page, 10);
    assert!(
        heights.iter().all(|height| *height == ROW_HEIGHT),
        "{heights:?}"
    );
}

/// The rows drawn and the rows the paging, the scroll bar and the wheel count are one height:
/// a list of ten spaced rows shows ten rows, and its page is ten.
#[tokio::test]
async fn spaced_rows_are_drawn_as_high_as_the_page_counts_them() {
    let _spaced = Spacing::of(6.0);
    let root = folder();
    let mut harness = Harness::headless(root.path()).await;
    let (heights, page) = page(&mut harness, Size::new(400.0, 10.0 * (ROW_HEIGHT + 6.0))).await;
    assert_eq!(page, 10, "not the 12 rows of the plain height");
    assert_eq!(heights.len(), 10);
    assert!(
        heights.iter().all(|height| *height == ROW_HEIGHT + 6.0),
        "{heights:?}"
    );
}

#[tokio::test]
async fn the_brief_view_keeps_its_rows_and_its_page_in_step() {
    let _spaced = Spacing::of(4.0);
    let root = folder();
    let mut harness = Harness::headless(root.path()).await;
    harness.press("Ctrl+F1").await;
    assert!(harness.app.pane(PanelId::Left).brief());
    let (heights, page) = page(&mut harness, Size::new(600.0, 7.0 * (ROW_HEIGHT + 4.0))).await;
    assert_eq!(page, 7);
    assert!(
        heights.iter().all(|height| *height == ROW_HEIGHT + 4.0),
        "{heights:?}"
    );
}

/// The height of the editor of the row being renamed in the list, laid out as the window does.
async fn list_editor_height(harness: &mut Harness) -> f32 {
    harness.press("ArrowDown").await;
    harness.press("Shift+F6").await;
    let node = drawn(harness, Size::new(400.0, 300.0)).await;
    let pane = harness.app.pane(PanelId::Left);
    let at = pane.cursor_row() - pane.top();
    assert!(harness.app.renames(PanelId::Left, pane.cursor_row()));
    let rows = rows_of(&node, pane.page_rows()).expect("the rows are in the list");
    rows[at].children()[0].size().height
}

/// The row being renamed in place is as high as the rows around it, so the list does not jump.
#[tokio::test]
async fn the_rename_editor_is_as_high_as_a_spaced_row() {
    let _spaced = Spacing::of(6.0);
    let root = folder();
    let mut harness = Harness::headless(root.path()).await;
    assert_eq!(list_editor_height(&mut harness).await, ROW_HEIGHT + 6.0);
}

/// At a list font of 16 the spaced editor is the font's row (28) and the spacing, as the rows are.
#[tokio::test]
async fn the_rename_editor_follows_the_list_font_with_spacing() {
    let _spaced = Spacing::with_list_size(6.0, 16.0);
    let root = folder();
    let mut harness = Harness::headless(root.path()).await;
    assert_eq!(list_editor_height(&mut harness).await, 28.0 + 6.0);
}

/// Without spacing, too: the rows below stay where they are.
#[tokio::test]
async fn the_rename_editor_without_spacing_is_as_high_as_its_row() {
    let _plain = Spacing::with_list_size(0.0, 16.0);
    let root = folder();
    let mut harness = Harness::headless(root.path()).await;
    assert_eq!(list_editor_height(&mut harness).await, 28.0);
}

/// A tile's name editor stays the tile's one label line, whatever the row spacing.
#[test]
fn the_rename_editor_of_a_tile_ignores_the_row_spacing() {
    let _spaced = Spacing::of(12.0);
    assert_eq!(super::grid::tile_editor_height(), ROW_HEIGHT);
}
