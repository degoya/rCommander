//! What the stores of named records share (RC-120-33): the column sets and the workspaces each
//! keep rows with a name unique without regard to case and a spec read back as untrusted.

use rc_db::DbError;

use crate::EngineError;

/// A failed write of a named record: `taken()` when the unique index refused the name, the
/// database's error otherwise.
pub(crate) fn write_error<E: Into<EngineError>>(
    error: DbError,
    taken: impl FnOnce() -> E,
) -> EngineError {
    if error.is_unique_violation() {
        taken().into()
    } else {
        EngineError::Database(error)
    }
}

/// The records that read, in their order: each row comes with its id and either the record or
/// its error's code; one that does not read is left out with a warning naming `what`.
pub(crate) fn readable<T>(
    rows: impl IntoIterator<Item = (i64, Result<T, &'static str>)>,
    what: &str,
) -> Vec<T> {
    rows.into_iter()
        .filter_map(|(id, read)| {
            read.map_err(|code| tracing::warn!(id, code, "a stored {what} is left out"))
                .ok()
        })
        .collect()
}
