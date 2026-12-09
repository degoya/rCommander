//! The trees a person orders by hand (RC-120-32): the directory hotlist and the Start menu.
//!
//! Both stores check the same things before they write, inside the caller's `BEGIN IMMEDIATE`
//! transaction: a parent exists and holds rows (a hotlist folder, a submenu), a folder never moves
//! into itself or below, and nothing nests deeper than the tree's limit. Those checks live here
//! once; each store keeps its rows' fields and maps a [`Refusal`] to its own error.
//!
//! Every query is a literal per tree, written for the tree's index: the hotlist's
//! `hotlist_parent` covers `ifnull(parent_id, 0)` (migration 0008), the Start menu's
//! `start_menu_items_parent` covers `parent_id` (migration 0027). A hotlist id is never 0
//! (`AUTOINCREMENT` starts at 1), so `ifnull(parent_id, 0) = <id>` is `parent_id = <id>`.

use sqlx::SqliteConnection;

use crate::{HOTLIST_MAX_DEPTH, START_MENU_MAX_DEPTH};

/// Which tree a check or a write runs in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tree {
    /// `hotlist`: a row without a location is a folder.
    Hotlist,
    /// `start_menu_items`: a row of kind `submenu` holds rows.
    StartMenu,
}

/// Why a tree refused a change; each store answers it as its own error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Refusal {
    /// No row has this id.
    NotFound { id: i64 },
    /// The row is no folder (no submenu), so it holds no rows.
    NotAFolder { id: i64 },
    /// A folder would move into itself or below.
    Cycle,
    /// The tree would nest deeper than `max` levels.
    TooDeep { max: usize },
}

/// A store's error: what a refusal and a failed query become.
pub(crate) trait TreeError: From<Refusal> + From<sqlx::Error> {}

impl<E: From<Refusal> + From<sqlx::Error>> TreeError for E {}

impl Tree {
    /// How deep the tree nests; the top level is 1.
    pub(crate) const fn max_depth(self) -> usize {
        match self {
            Self::Hotlist => HOTLIST_MAX_DEPTH,
            Self::StartMenu => START_MENU_MAX_DEPTH,
        }
    }

    /// The walks' limit: a file whose rows were edited into a loop still ends.
    fn walk_limit(self) -> i64 {
        i64::try_from(self.max_depth() * 2).unwrap_or(i64::MAX)
    }

    /// Whether the row `id` holds rows; no row when there is none.
    const fn holds_rows(self) -> &'static str {
        match self {
            Self::Hotlist => "SELECT location IS NULL FROM hotlist WHERE id = ?",
            Self::StartMenu => "SELECT kind = 'submenu' FROM start_menu_items WHERE id = ?",
        }
    }

    /// The row and the rows above it, nearest first, at most `LIMIT ?` of them.
    const fn up(self) -> &'static str {
        match self {
            Self::Hotlist => {
                "WITH RECURSIVE up(id, parent_id) AS (SELECT id, parent_id FROM hotlist \
                 WHERE id = ? UNION ALL SELECT hotlist.id, hotlist.parent_id FROM hotlist \
                 JOIN up ON hotlist.id = up.parent_id) SELECT id FROM up LIMIT ?"
            }
            Self::StartMenu => {
                "WITH RECURSIVE up(id, parent_id) AS (SELECT id, parent_id FROM start_menu_items \
                 WHERE id = ? UNION ALL SELECT start_menu_items.id, start_menu_items.parent_id \
                 FROM start_menu_items JOIN up ON start_menu_items.id = up.parent_id) \
                 SELECT id FROM up LIMIT ?"
            }
        }
    }

    /// The rows of a subtree, its root counted, and its levels; the walk stops at `level < ?`.
    pub(crate) const fn below(self) -> &'static str {
        match self {
            Self::Hotlist => {
                "WITH RECURSIVE below(id, level) AS (SELECT ?, 1 UNION ALL \
                 SELECT hotlist.id, below.level + 1 FROM hotlist JOIN below \
                 ON ifnull(hotlist.parent_id, 0) = below.id WHERE below.level < ?) \
                 SELECT COUNT(*), max(level) FROM below"
            }
            Self::StartMenu => {
                "WITH RECURSIVE below(id, level) AS (SELECT ?, 1 UNION ALL \
                 SELECT start_menu_items.id, below.level + 1 FROM start_menu_items JOIN below \
                 ON start_menu_items.parent_id = below.id WHERE below.level < ?) \
                 SELECT COUNT(*), max(level) FROM below"
            }
        }
    }

    /// The ids of the level `parent` (`NULL` for the top) in their order, one id left out.
    pub(crate) const fn siblings(self) -> &'static str {
        match self {
            Self::Hotlist => {
                "SELECT id FROM hotlist WHERE ifnull(parent_id, 0) = ifnull(?, 0) AND id <> ? \
                 ORDER BY sort_order, id"
            }
            Self::StartMenu => {
                "SELECT id FROM start_menu_items WHERE parent_id IS ? AND id <> ? \
                 ORDER BY position, id"
            }
        }
    }

    /// One past the largest place on the level `parent`; 0 on an empty one.
    pub(crate) const fn next_place(self) -> &'static str {
        match self {
            Self::Hotlist => {
                "SELECT ifnull(max(sort_order) + 1, 0) FROM hotlist \
                 WHERE ifnull(parent_id, 0) = ifnull(?, 0)"
            }
            Self::StartMenu => {
                "SELECT ifnull(max(position) + 1, 0) FROM start_menu_items WHERE parent_id IS ?"
            }
        }
    }

    /// Puts one row into a level at a place.
    const fn place(self) -> &'static str {
        match self {
            Self::Hotlist => {
                "UPDATE hotlist SET parent_id = ?, sort_order = ?, \
                 updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') WHERE id = ?"
            }
            Self::StartMenu => {
                "UPDATE start_menu_items SET parent_id = ?, position = ?, \
                 updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') WHERE id = ?"
            }
        }
    }

    /// Removes one row; the rows below go with it (`ON DELETE CASCADE`).
    const fn delete(self) -> &'static str {
        match self {
            Self::Hotlist => "DELETE FROM hotlist WHERE id = ?",
            Self::StartMenu => "DELETE FROM start_menu_items WHERE id = ?",
        }
    }
}

/// Whether the row `id` holds rows.
async fn holds_rows<E: TreeError>(
    connection: &mut SqliteConnection,
    tree: Tree,
    id: i64,
) -> Result<bool, E> {
    sqlx::query_scalar::<_, bool>(tree.holds_rows())
        .bind(id)
        .fetch_optional(&mut *connection)
        .await?
        .ok_or_else(|| Refusal::NotFound { id }.into())
}

/// The folder `parent` and the folders above it, nearest first; empty for the top. The parent
/// must be a folder.
async fn path_to_top<E: TreeError>(
    connection: &mut SqliteConnection,
    tree: Tree,
    parent: Option<i64>,
) -> Result<Vec<i64>, E> {
    let Some(parent) = parent else {
        return Ok(Vec::new());
    };
    if !holds_rows::<E>(connection, tree, parent).await? {
        return Err(Refusal::NotAFolder { id: parent }.into());
    }
    Ok(sqlx::query_scalar(tree.up())
        .bind(parent)
        .bind(tree.walk_limit())
        .fetch_all(&mut *connection)
        .await?)
}

/// The rows of `id`'s subtree, itself counted, and its levels: `(1, 1)` for an entry or an
/// empty folder.
async fn subtree(
    connection: &mut SqliteConnection,
    tree: Tree,
    id: i64,
) -> sqlx::Result<(u64, usize)> {
    let (rows, height): (i64, i64) = sqlx::query_as(tree.below())
        .bind(id)
        .bind(tree.walk_limit())
        .fetch_one(&mut *connection)
        .await?;
    Ok((
        u64::try_from(rows).unwrap_or(0),
        usize::try_from(height).unwrap_or(tree.max_depth() + 1),
    ))
}

/// Refuses a row added to `parent` (the top when `None`): the parent missing or no folder, or
/// nesting too deep.
///
/// # Errors
///
/// [`Refusal::NotFound`], [`Refusal::NotAFolder`], [`Refusal::TooDeep`], or the read fails.
pub(crate) async fn check_add<E: TreeError>(
    connection: &mut SqliteConnection,
    tree: Tree,
    parent: Option<i64>,
) -> Result<(), E> {
    if path_to_top::<E>(connection, tree, parent).await?.len() + 1 > tree.max_depth() {
        return Err(Refusal::TooDeep {
            max: tree.max_depth(),
        }
        .into());
    }
    Ok(())
}

/// The place after the last row of `parent`; 0 when it has none.
///
/// # Errors
///
/// The read fails.
pub(crate) async fn next_place(
    connection: &mut SqliteConnection,
    tree: Tree,
    parent: Option<i64>,
) -> sqlx::Result<i64> {
    sqlx::query_scalar(tree.next_place())
        .bind(parent)
        .fetch_one(&mut *connection)
        .await
}

/// Moves the row `id`, a folder with everything in it, into `parent` (the top when `None`) at
/// `position` among its rows, or after the last; the rows there are numbered anew.
///
/// # Errors
///
/// A row missing, the parent no folder, a folder into itself or below, nesting too deep, or a
/// write fails; the caller's transaction then leaves the order as it was.
pub(crate) async fn move_row<E: TreeError>(
    connection: &mut SqliteConnection,
    tree: Tree,
    id: i64,
    parent: Option<i64>,
    position: Option<usize>,
) -> Result<(), E> {
    holds_rows::<E>(connection, tree, id).await?;
    let above = path_to_top::<E>(connection, tree, parent).await?;
    if above.contains(&id) {
        return Err(Refusal::Cycle.into());
    }
    if above.len() + subtree(connection, tree, id).await?.1 > tree.max_depth() {
        return Err(Refusal::TooDeep {
            max: tree.max_depth(),
        }
        .into());
    }
    let mut siblings: Vec<i64> = sqlx::query_scalar(tree.siblings())
        .bind(parent)
        .bind(id)
        .fetch_all(&mut *connection)
        .await?;
    let at = position.unwrap_or(siblings.len()).min(siblings.len());
    siblings.insert(at, id);
    for (order, sibling) in (0_i64..).zip(siblings) {
        sqlx::query(tree.place())
            .bind(parent)
            .bind(order)
            .bind(sibling)
            .execute(&mut *connection)
            .await?;
    }
    Ok(())
}

/// Removes the row `id`; a folder goes with everything in it. The rows removed, the row itself
/// counted.
///
/// # Errors
///
/// [`Refusal::NotFound`], or the write fails.
pub(crate) async fn delete_row<E: TreeError>(
    connection: &mut SqliteConnection,
    tree: Tree,
    id: i64,
) -> Result<u64, E> {
    holds_rows::<E>(connection, tree, id).await?;
    let (removed, _) = subtree(connection, tree, id).await?;
    sqlx::query(tree.delete())
        .bind(id)
        .execute(&mut *connection)
        .await?;
    Ok(removed)
}

#[cfg(test)]
#[path = "tree_tests.rs"]
mod tests;
