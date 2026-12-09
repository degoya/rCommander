//! What every level of the connection tree checks before a row is added, renamed or moved
//! (RC-120-32): a name is taken once per folder, ignoring ASCII case like the unique indexes
//! (`connection_folders_name`, `connections_name`, `credentials_name`).

use sqlx::SqliteConnection;

use crate::connections::{ConnectionError, FolderId, TreeResult};

/// Which rows a name is unique among.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Named {
    /// A folder among the folders of its parent.
    Folders,
    /// A connection among the connections of its folder.
    Connections,
    /// A shared credential among the credentials of its folder.
    Credentials,
}

impl Named {
    /// Whether another row of the level (`?`, `NULL` for the top) than `id <> ?` has the name.
    const fn taken(self) -> &'static str {
        match self {
            Self::Folders => {
                "SELECT EXISTS (SELECT 1 FROM connection_folders \
                 WHERE ifnull(parent_id, 0) = ifnull(?, 0) \
                 AND name = ? COLLATE NOCASE AND id <> ?)"
            }
            Self::Connections => {
                "SELECT EXISTS (SELECT 1 FROM connections \
                 WHERE ifnull(folder_id, 0) = ifnull(?, 0) \
                 AND name = ? COLLATE NOCASE AND id <> ?)"
            }
            Self::Credentials => {
                "SELECT EXISTS (SELECT 1 FROM credentials \
                 WHERE ifnull(folder_id, 0) = ifnull(?, 0) \
                 AND name = ? COLLATE NOCASE AND id <> ?)"
            }
        }
    }
}

/// Fails with [`ConnectionError::NameTaken`] when another row of `named` in `level` (other than
/// the row `except`) has `name`, ignoring ASCII case like the unique index.
///
/// # Errors
///
/// [`ConnectionError::NameTaken`], or the read fails.
pub(super) async fn require_free_name(
    connection: &mut SqliteConnection,
    named: Named,
    level: Option<FolderId>,
    name: &str,
    except: Option<i64>,
) -> TreeResult<()> {
    let taken: bool = sqlx::query_scalar(named.taken())
        .bind(level.map(|level| level.0))
        .bind(name)
        .bind(except.unwrap_or(0))
        .fetch_one(&mut *connection)
        .await?;
    if taken {
        return Err(ConnectionError::NameTaken {
            name: name.to_owned(),
        });
    }
    Ok(())
}
