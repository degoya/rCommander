//! Dropping a dragged node (RC-100-63). The tree (`rcubes::tree`) says where the pointer stands:
//! in the upper third of a row before it, in the lower third behind it, in the middle of a folder
//! into the folder (of any other row the nearer half decides); below the last row is the end of the
//! root. A node dropped beside one of another kind goes to its own kind's edge of that level
//! (folders come first, then connections, then shared credentials), as the tree cannot show it
//! elsewhere. A place [`plan`] has no move for is not offered.

use rc_engine::FolderId;
use rcubes::tree::Spot;

use super::{
    TreeItem,
    arrange::{Move, moved, place},
    tree::TreeState,
};

/// The move that drops `item` at `spot`; `None` when nothing would change or it cannot go there
/// (into itself, a folder inside it, or anything that is no folder).
pub fn plan(tree: &TreeState, item: TreeItem, spot: &Spot<TreeItem>) -> Option<Move> {
    let parent = match spot.parent {
        None => None,
        Some(TreeItem::Folder(folder)) => Some(folder),
        Some(_) => return None,
    };
    let to = match spot.before {
        Some(target) if target == item => return None,
        Some(target) => before(tree, item, target, parent),
        None => None,
    };
    if let TreeItem::Folder(id) = item
        && inside(tree, parent, id)
    {
        return None;
    }
    if tree.parent_of(item) == parent {
        match place(tree, item, parent) {
            // Its own place (counted without itself), or the end where it is the last.
            Some((now, count)) if to.unwrap_or(count.saturating_sub(1)) == now => return None,
            // A credential in its own folder already: no place to change.
            None => return None,
            Some(_) => {}
        }
    }
    Some(Move {
        command: moved(tree, item, parent, to)?,
        open: parent,
    })
}

/// The position for `item` before `target` in `parent`: among its own kind's siblings without
/// itself; at its kind's edge when `target` is of another kind.
fn before(
    tree: &TreeState,
    item: TreeItem,
    target: TreeItem,
    parent: Option<FolderId>,
) -> Option<usize> {
    let same = matches!(
        (item, target),
        (TreeItem::Folder(_), TreeItem::Folder(_))
            | (TreeItem::Connection(_), TreeItem::Connection(_))
    );
    if !same {
        // A connection beside a folder goes first among the connections; everything else to
        // the end of its kind.
        return match (item, target) {
            (TreeItem::Connection(_), TreeItem::Folder(_)) => Some(0),
            _ => None,
        };
    }
    let (at, _) = place(tree, target, parent)?;
    // Counted without the dragged node when it stands before the target on this level.
    let before_target = tree.parent_of(item) == parent
        && place(tree, item, parent).is_some_and(|(own, _)| own < at);
    Some(if before_target { at - 1 } else { at })
}

/// Whether the folder `parent` is the folder `id` or inside it.
fn inside(tree: &TreeState, parent: Option<FolderId>, id: FolderId) -> bool {
    let mut current = parent;
    // A tree is never deeper than this; the bound only stops a damaged one from looping.
    for _ in 0..=rc_engine::MAX_DEPTH {
        match current {
            Some(folder) if folder == id => return true,
            Some(folder) => current = tree.parent_of(TreeItem::Folder(folder)),
            None => return false,
        }
    }
    false
}

#[cfg(test)]
#[path = "drop_tests.rs"]
mod tests;
