use iced::{
    Element, Font, Pixels, Size,
    advanced::{layout, renderer::Headless, widget::Tree},
};
use rc_engine::PanelId;
use tempfile::TempDir;

use crate::{
    app::{
        Message,
        harness::{Harness, Spacing},
    },
    theme::{self, ROW_HEIGHT},
};

fn folder() -> TempDir {
    let names: Vec<String> = (0..40).map(|i| format!("f{i:02}.txt")).collect();
    let entries: Vec<(&str, &str)> = names.iter().map(|name| (name.as_str(), "x")).collect();
    crate::app::harness::tree(&entries)
}

/// `element` laid out in `size` by the software renderer, as the window lays it out.
async fn laid_out(element: Element<'_, Message>, size: Size) -> layout::Node {
    let mut element = element;
    let renderer =
        <iced::Renderer as Headless>::new(Font::DEFAULT, Pixels(13.0), Some("tiny-skia"))
            .await
            .expect("the software renderer");
    let mut tree = Tree::new(element.as_widget());
    let limits = layout::Limits::new(Size::ZERO, size);
    element
        .as_widget_mut()
        .layout(&mut tree, &renderer, &limits)
}

/// Whether the `children` are one column of boxes: one left edge, each under the one before.
fn stacked(children: &[layout::Node]) -> bool {
    children.windows(2).all(|pair| {
        let (above, below) = (pair[0].bounds(), pair[1].bounds());
        above.x == below.x && above.y + above.height == below.y
    })
}

/// The heights of the `count` children of the first node that has that many, stacked as rows.
fn heights_of(node: &layout::Node, count: usize) -> Option<Vec<f32>> {
    if node.children().len() == count && stacked(node.children()) {
        return Some(
            node.children()
                .iter()
                .map(|row| row.size().height)
                .collect(),
        );
    }
    node.children()
        .iter()
        .find_map(|child| heights_of(child, count))
}

/// The list of the left panel in `size`, after the window measured it: the heights of the rows
/// of its first column and the rows the panel counts on a page. The last row drawn may be cut
/// short by the list's padding, so only the rows before it tell the height.
async fn drawn(harness: &mut Harness, size: Size) -> (Vec<f32>, usize) {
    harness.send(Message::Viewport(PanelId::Left, size)).await;
    let pane = harness.app.pane(PanelId::Left);
    let page = pane.page_rows();
    let shown = if pane.brief() {
        page
    } else {
        pane.visible_range().len()
    };
    let list = harness.app.list(PanelId::Left, theme::tokens(false));
    let node = laid_out(list, size).await;
    let heights = heights_of(&node, shown).expect("the rows are in the list");
    (heights[..page - 1].to_vec(), page)
}

#[tokio::test]
async fn rows_without_spacing_are_as_high_as_before() {
    let _off = Spacing::of(0.0);
    let root = folder();
    let mut harness = Harness::headless(root.path()).await;
    let (heights, page) = drawn(&mut harness, Size::new(400.0, 10.0 * ROW_HEIGHT)).await;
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
    let (heights, page) = drawn(&mut harness, Size::new(400.0, 10.0 * (ROW_HEIGHT + 6.0))).await;
    assert_eq!(page, 10, "not the 12 rows of the plain height");
    assert_eq!(
        heights.len(),
        9,
        "the rows before the last, which the padding cuts"
    );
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
    let (heights, page) = drawn(&mut harness, Size::new(600.0, 7.0 * (ROW_HEIGHT + 4.0))).await;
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
    let size = Size::new(400.0, 300.0);
    harness.send(Message::Viewport(PanelId::Left, size)).await;
    let pane = harness.app.pane(PanelId::Left);
    let range = pane.visible_range();
    let (at, shown) = (pane.cursor_row() - range.start, range.len());
    let list = harness.app.list(PanelId::Left, theme::tokens(false));
    let node = laid_out(list, size).await;
    heights_of(&node, shown).expect("the rows are in the list")[at]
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

/// With no spacing the editor keeps the height it had, whatever the list font.
#[tokio::test]
async fn the_rename_editor_without_spacing_keeps_its_fixed_height() {
    let _plain = Spacing::with_list_size(0.0, 16.0);
    let root = folder();
    let mut harness = Harness::headless(root.path()).await;
    assert_eq!(list_editor_height(&mut harness).await, ROW_HEIGHT);
}

/// A tile's name editor stays the tile's one label line, whatever the row spacing.
#[test]
fn the_rename_editor_of_a_tile_ignores_the_row_spacing() {
    let _spaced = Spacing::of(12.0);
    assert_eq!(super::grid::tile_editor_height(), ROW_HEIGHT);
}
