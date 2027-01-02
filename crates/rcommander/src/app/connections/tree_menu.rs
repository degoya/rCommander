//! The tree's context menu (RC-100-63): a right click on a row, Shift+F10 or the context-menu
//! key opens it at the cursor's row. It lists the toolbar's actions and a new connection, a new
//! folder and a copy, each with its key; an action that cannot run is greyed out and passed by
//! the arrows. Drawn and worked like every drawn menu (`app/popup/menu.rs`). Opening measures the tree's side and its list, so the card
//! stands under the row even in a scrolled list ([`spot`]).

use super::{
    ConnMsg, ConnectionManager,
    tree_edit::{TreeAction, TreeMsg},
    view::{TREE_SCROLL_ID, TREE_SIDE_ID},
};
use crate::{
    app::{Effect, Message, popup},
    theme,
};
use iced::{
    Point, Rectangle, Task, Vector,
    advanced::widget::{
        Id, Operation, operate,
        operation::{Outcome, Scrollable},
    },
};

/// Pixels a level of the tree indents (`view/tree.rs`) and the room of a row's sign.
const INDENT: f32 = 16.0;
const SIGN: f32 = 24.0;
/// The space between two rows of the tree.
const ROW_SPACING: f32 = 1.0;

/// The open menu.
#[derive(Debug, Clone, PartialEq)]
pub struct TreeMenu {
    /// Its top-left corner in the tree's side; `None` until measured.
    pub at: Option<Point>,
}

impl ConnectionManager {
    /// Shift+F10, the context-menu key or a right click: the menu opens at the cursor's row.
    pub(super) fn open_menu(&mut self) -> Vec<Effect> {
        self.pending = None;
        self.edit.menu = Some(TreeMenu { at: None });
        let rows = self.tree.rows();
        let (row, depth) = self
            .tree
            .cursor_index(&rows)
            .map_or((0, 0), |at| (at, rows[at].depth));
        vec![Effect::Task(measure(row, depth))]
    }

    /// The menu's own messages.
    pub(super) fn menu_message(&mut self, message: TreeMsg) -> Vec<Effect> {
        match (message, self.edit.menu.as_mut()) {
            (TreeMsg::Placed(Some(at)), Some(menu)) => menu.at = Some(at),
            (TreeMsg::Placed(None) | TreeMsg::MenuClose, _) => self.edit.menu = None,
            _ => {}
        }
        Vec::new()
    }
}

/// Where a menu of `entries` opens for the row `row` at `depth` in a list scrolled by
/// `scrolled` pixels: just under the row, beside its sign, in the tree's side `side`, whose list
/// is `list` (both in window coordinates). Moved up when the card would pass the side's bottom; at
/// the list's top when the row is scrolled out of sight. The card is as wide as its entries, and
/// drawing it keeps it inside the side's right edge (`popup::drawn`).
pub fn spot(
    side: Rectangle,
    list: Rectangle,
    scrolled: f32,
    (row, depth): (usize, usize),
    entries: usize,
) -> Point {
    let card = popup::card_height(entries);
    let pitch = theme::ROW_HEIGHT + ROW_SPACING;
    let under = list.y + (row as f32 + 1.0) * pitch - scrolled;
    let under = if under < list.y || under > list.y + list.height {
        list.y
    } else {
        under
    };
    let x = (list.x + INDENT * depth as f32 + SIGN).max(side.x);
    let y = under.min(side.y + side.height - card).max(side.y);
    Point::new(x - side.x, y - side.y)
}

/// Measures the tree's side and list, and answers where the menu for the row `row` at `depth`
/// stands.
fn measure(row: usize, depth: usize) -> Task<Message> {
    operate(Bounds::default()).map(move |(side, list)| {
        let at = side.zip(list).map(|(side, (list, scrolled))| {
            spot(side, list, scrolled, (row, depth), TreeAction::MENU.len())
        });
        Message::Connections(ConnMsg::Tree(TreeMsg::Placed(at)))
    })
}

/// What [`Bounds`] finds: the side's bounds, the list's bounds and how far it is scrolled.
type Found = (Option<Rectangle>, Option<(Rectangle, f32)>);

/// A widget operation that finds the tree's side and its scrolled list.
#[derive(Default)]
struct Bounds {
    side: Option<Rectangle>,
    list: Option<(Rectangle, f32)>,
}

impl Operation<Found> for Bounds {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<Found>)) {
        operate(self);
    }

    fn container(&mut self, id: Option<&Id>, bounds: Rectangle) {
        if id == Some(&Id::new(TREE_SIDE_ID)) {
            self.side = Some(bounds);
        }
    }

    fn scrollable(
        &mut self,
        id: Option<&Id>,
        bounds: Rectangle,
        content_bounds: Rectangle,
        translation: Vector,
        _state: &mut dyn Scrollable,
    ) {
        if id == Some(&Id::new(TREE_SCROLL_ID)) {
            // The list tells where its rows stand now, not how far they are moved.
            self.list = Some((bounds, translation.y + bounds.y - content_bounds.y));
        }
    }

    fn finish(&self) -> Outcome<Found> {
        Outcome::Some((self.side, self.list))
    }
}

#[cfg(test)]
#[path = "tree_menu_tests.rs"]
mod tests;
