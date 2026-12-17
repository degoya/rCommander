//! The flat lists a person orders by hand (RC-120-32): column sets and workspaces. A move takes a
//! row out of the list, puts it at the place asked for and numbers the list 0, 1, 2, ... again,
//! in one transaction; a delete removes one row and leaves the gap, which the next move closes.

use sqlx::{Connection as _, SqliteConnection};

use crate::{Db, Result};

/// Which list a move or a delete runs in; every query is a literal per list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum List {
    /// `column_sets`, ordered by `position`.
    ColumnSets,
    /// `workspaces`, ordered by `sort_order`.
    Workspaces,
}

impl List {
    /// Every id in the list's order.
    const fn ids(self) -> &'static str {
        match self {
            Self::ColumnSets => "SELECT id FROM column_sets ORDER BY position, id",
            Self::Workspaces => "SELECT id FROM workspaces ORDER BY sort_order, id",
        }
    }

    /// Gives one row its place.
    const fn renumber(self) -> &'static str {
        match self {
            Self::ColumnSets => "UPDATE column_sets SET position = ? WHERE id = ?",
            Self::Workspaces => "UPDATE workspaces SET sort_order = ? WHERE id = ?",
        }
    }

    /// Removes one row.
    const fn delete(self) -> &'static str {
        match self {
            Self::ColumnSets => "DELETE FROM column_sets WHERE id = ?",
            Self::Workspaces => "DELETE FROM workspaces WHERE id = ?",
        }
    }
}

/// Puts the row `id` of `list` at `position` (from 0, the last place when beyond it) and numbers
/// the list anew, in one transaction; whether there was such a row.
///
/// # Errors
///
/// A read or write fails; the order stays as it was.
pub(crate) async fn reorder(db: &Db, list: List, id: i64, position: usize) -> Result<bool> {
    let mut writer = db.writer().await;
    let mut tx = writer.begin_with("BEGIN IMMEDIATE").await?;
    let mut order: Vec<i64> = sqlx::query_scalar(list.ids()).fetch_all(&mut *tx).await?;
    let Some(from) = order.iter().position(|&known| known == id) else {
        return Ok(false);
    };
    let moved = order.remove(from);
    order.insert(position.min(order.len()), moved);
    for (place, row) in (0_i64..).zip(order) {
        sqlx::query(list.renumber())
            .bind(place)
            .bind(row)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(true)
}

/// Removes the row `id` of `list` on `connection`; whether there was one.
///
/// # Errors
///
/// The write fails.
pub(crate) async fn delete(connection: &mut SqliteConnection, list: List, id: i64) -> Result<bool> {
    let deleted = sqlx::query(list.delete())
        .bind(id)
        .execute(connection)
        .await?
        .rows_affected();
    Ok(deleted > 0)
}
