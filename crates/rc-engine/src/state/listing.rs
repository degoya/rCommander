//! A folder's entries as a panel shows them.

use std::sync::Arc;

use rc_vfs::{Entry, Vfs, VfsPath};

use crate::{
    EngineError, SortOrder,
    sort::{names_for, sort_entries},
};

/// The entries of `path` in `sort` order; hidden and system entries only with `show_hidden`, never
/// what the ignore list hides.
pub(crate) async fn list_sorted(
    vfs: &Arc<dyn Vfs>,
    path: &VfsPath,
    sort: SortOrder,
    show_hidden: bool,
) -> Result<Vec<Entry>, EngineError> {
    let mut entries = vfs.list(&path.path).await?;
    if !show_hidden {
        entries.retain(|entry| !is_hidden(entry));
    }
    // The ignore list hides whatever the hidden-files switch says (RC-100-92).
    crate::ignore_list::retain_shown(path, &mut entries);
    sort_entries(&mut entries, sort, names_for(path));
    Ok(entries)
}

/// Whether a panel hides `entry` unless hidden files are shown: a dot file, or on Windows the
/// hidden or the system attribute, which Total Commander's switch covers together.
pub(crate) fn is_hidden(entry: &Entry) -> bool {
    entry.hidden || entry.attributes.windows.is_some_and(|flags| flags.system)
}
