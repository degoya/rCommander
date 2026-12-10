//! The Start menu (`start_menu_items`, migration 0027, RC-100-86): Total Commander's menu
//! "Start", entries, submenus and separators in the order a person gave them.
//!
//! Every write is one `BEGIN IMMEDIATE` transaction that checks before it writes, with the
//! hotlist's checks (`tree.rs`): a parent exists and is a submenu, a submenu never moves into
//! itself or below, nothing nests deeper than [`START_MENU_MAX_DEPTH`], the menu holds at most
//! [`MAX_START_MENU_ITEMS`] rows and a field at most [`crate::MAX_USER_COMMAND_FIELD`]
//! characters. A submenu removed takes its rows with it (`ON DELETE CASCADE`).

use sqlx::{Connection as _, Row as _, SqliteConnection, sqlite::SqliteRow};

use crate::{
    Db,
    tree::{self, Refusal, Tree},
    user_commands::{
        CommandFields, StoreResult, UserCommandStoreError, check_field, check_fields,
        fields_from_row,
    },
};

/// The most rows of the Start menu, submenus and separators counted.
pub const MAX_START_MENU_ITEMS: usize = 512;

/// How deep the Start menu nests; the top level is 1.
pub const START_MENU_MAX_DEPTH: usize = 8;

/// One row of the Start menu to store.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StartMenuRecord {
    /// `item`, `submenu` or `separator`.
    pub kind: String,
    pub title: String,
    /// An entry's command; empty fields for a submenu or a separator.
    pub fields: CommandFields,
}

/// One row of the Start menu as stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredStartMenuItem {
    pub id: i64,
    /// The submenu it is in; `None` at the top.
    pub parent_id: Option<i64>,
    /// Its place among its siblings.
    pub position: i64,
    pub record: StartMenuRecord,
}

impl StoredStartMenuItem {
    /// Whether it is a submenu, the only kind that holds rows.
    #[must_use]
    pub fn is_submenu(&self) -> bool {
        self.record.kind == "submenu"
    }
}

/// The columns of a row; literal, so every query stays a literal.
macro_rules! columns {
    () => {
        "id, parent_id, position, kind, title, command_kind, command, params, folder, show, \
         elevated"
    };
}

fn item_from_row(row: &SqliteRow) -> sqlx::Result<StoredStartMenuItem> {
    Ok(StoredStartMenuItem {
        id: row.try_get("id")?,
        parent_id: row.try_get("parent_id")?,
        position: row.try_get("position")?,
        record: StartMenuRecord {
            kind: row.try_get("kind")?,
            title: row.try_get("title")?,
            fields: fields_from_row(row, "command_kind")?,
        },
    })
}

impl Db {
    /// Every row, the top level first, each level in its order; the engine builds the tree.
    ///
    /// # Errors
    ///
    /// The read fails.
    pub async fn start_menu(&self) -> StoreResult<Vec<StoredStartMenuItem>> {
        let rows = sqlx::query(concat!(
            "SELECT ",
            columns!(),
            " FROM start_menu_items ORDER BY ifnull(parent_id, 0), position, id"
        ))
        .fetch_all(self.readers())
        .await?;
        Ok(rows
            .iter()
            .map(item_from_row)
            .collect::<sqlx::Result<Vec<_>>>()?)
    }

    /// The row `id`.
    ///
    /// # Errors
    ///
    /// [`UserCommandStoreError::NotFound`], or the read fails.
    pub async fn start_menu_item(&self, id: i64) -> StoreResult<StoredStartMenuItem> {
        let mut reader = self.readers().acquire().await?;
        fetch(&mut reader, id).await
    }

    /// Adds a row after the last one of `parent` (the top when `None`).
    ///
    /// # Errors
    ///
    /// The menu full, the parent missing or no submenu, nesting too deep, a field too long, or
    /// the write fails; nothing is stored.
    pub async fn add_start_menu_item(
        &self,
        parent: Option<i64>,
        record: &StartMenuRecord,
    ) -> StoreResult<StoredStartMenuItem> {
        check_record(record)?;
        let mut writer = self.writer().await;
        let mut tx = writer.begin_with("BEGIN IMMEDIATE").await?;
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM start_menu_items")
            .fetch_one(&mut *tx)
            .await?;
        if usize::try_from(count).unwrap_or(usize::MAX) >= MAX_START_MENU_ITEMS {
            return Err(UserCommandStoreError::TooMany {
                max: MAX_START_MENU_ITEMS,
            });
        }
        tree::check_add::<UserCommandStoreError>(&mut tx, Tree::StartMenu, parent).await?;
        let position = tree::next_place(&mut tx, Tree::StartMenu, parent).await?;
        let id = sqlx::query(
            "INSERT INTO start_menu_items (parent_id, position, kind, title, command_kind, \
             command, params, folder, show, elevated) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(parent)
        .bind(position)
        .bind(&record.kind)
        .bind(&record.title)
        .bind(&record.fields.kind)
        .bind(&record.fields.command)
        .bind(&record.fields.params)
        .bind(&record.fields.folder)
        .bind(&record.fields.show)
        .bind(record.fields.elevated)
        .execute(&mut *tx)
        .await?
        .last_insert_rowid();
        let item = fetch(&mut tx, id).await?;
        tx.commit().await?;
        Ok(item)
    }

    /// Replaces the kind, title and command of the row `id`; its place stays.
    ///
    /// # Errors
    ///
    /// The row missing, a submenu with rows made another kind, a field too long, or the write
    /// fails; nothing changes.
    pub async fn update_start_menu_item(
        &self,
        id: i64,
        record: &StartMenuRecord,
    ) -> StoreResult<StoredStartMenuItem> {
        check_record(record)?;
        let mut writer = self.writer().await;
        let mut tx = writer.begin_with("BEGIN IMMEDIATE").await?;
        let current = fetch(&mut tx, id).await?;
        if current.is_submenu() && record.kind != "submenu" {
            let children: i64 =
                sqlx::query_scalar("SELECT COUNT(*) FROM start_menu_items WHERE parent_id = ?")
                    .bind(id)
                    .fetch_one(&mut *tx)
                    .await?;
            if children > 0 {
                return Err(UserCommandStoreError::NotEmpty { id });
            }
        }
        sqlx::query(
            "UPDATE start_menu_items SET kind = ?, title = ?, command_kind = ?, command = ?, \
             params = ?, folder = ?, show = ?, elevated = ?, \
             updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') WHERE id = ?",
        )
        .bind(&record.kind)
        .bind(&record.title)
        .bind(&record.fields.kind)
        .bind(&record.fields.command)
        .bind(&record.fields.params)
        .bind(&record.fields.folder)
        .bind(&record.fields.show)
        .bind(record.fields.elevated)
        .bind(id)
        .execute(&mut *tx)
        .await?;
        let item = fetch(&mut tx, id).await?;
        tx.commit().await?;
        Ok(item)
    }

    /// Moves a row, a submenu with everything in it, into `parent` (the top when `None`) at
    /// `position` among its rows, or after the last; the rows there are numbered anew.
    ///
    /// # Errors
    ///
    /// A row missing, the parent no submenu, a submenu into itself or below, nesting too deep,
    /// or the write fails; the order stays as it was.
    pub async fn move_start_menu_item(
        &self,
        id: i64,
        parent: Option<i64>,
        position: Option<usize>,
    ) -> StoreResult<StoredStartMenuItem> {
        let mut writer = self.writer().await;
        let mut tx = writer.begin_with("BEGIN IMMEDIATE").await?;
        tree::move_row::<UserCommandStoreError>(&mut tx, Tree::StartMenu, id, parent, position)
            .await?;
        let item = fetch(&mut tx, id).await?;
        tx.commit().await?;
        Ok(item)
    }

    /// Removes a row; a submenu goes with everything in it. The rows removed, the row itself
    /// counted.
    ///
    /// # Errors
    ///
    /// The row missing, or the write fails.
    pub async fn delete_start_menu_item(&self, id: i64) -> StoreResult<u64> {
        let mut writer = self.writer().await;
        let mut tx = writer.begin_with("BEGIN IMMEDIATE").await?;
        let removed =
            tree::delete_row::<UserCommandStoreError>(&mut tx, Tree::StartMenu, id).await?;
        tx.commit().await?;
        Ok(removed)
    }
}

/// Refuses a row whose fields are too long.
fn check_record(record: &StartMenuRecord) -> StoreResult<()> {
    check_field("title", &record.title)?;
    check_fields(&record.fields)
}

async fn fetch(connection: &mut SqliteConnection, id: i64) -> StoreResult<StoredStartMenuItem> {
    let row = sqlx::query(concat!(
        "SELECT ",
        columns!(),
        " FROM start_menu_items WHERE id = ?"
    ))
    .bind(id)
    .fetch_optional(&mut *connection)
    .await?
    .ok_or(UserCommandStoreError::NotFound { id })?;
    Ok(item_from_row(&row)?)
}

impl From<Refusal> for UserCommandStoreError {
    fn from(refusal: Refusal) -> Self {
        match refusal {
            Refusal::NotFound { id } => Self::NotFound { id },
            Refusal::NotAFolder { id } => Self::NotASubmenu { id },
            Refusal::Cycle => Self::Cycle,
            Refusal::TooDeep { max } => Self::TooDeep { max },
        }
    }
}

#[cfg(test)]
#[path = "start_menu_tests.rs"]
mod tests;
