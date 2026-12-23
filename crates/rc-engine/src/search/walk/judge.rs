//! One entry judged, the cheap conditions first: the name and the filters (size, date, attributes,
//! kind) from the listing, then a content plugin's field (`search/field.rs`, RC-130-01), and the
//! text inside last. The field goes before the text because a plugin sees only the files its
//! manifest claims and mostly reads their headers, while the text search reads a file to its end.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use rc_vfs::{Entry, EntryKind, Vfs, VfsError};

use super::{Walk, shape};
use crate::search::{
    SearchCancel, SearchEvent, SearchHit,
    archive::Scope,
    content::{ContentMatcher, Scan},
    field::Verdict,
};

impl Walk {
    /// The entry at `path` (in the archive `scope`, if any) reported when it matches: by name,
    /// the filters, a plugin's field and its content.
    pub(super) async fn judge(
        &mut self,
        path: PathBuf,
        scope: Option<Arc<Scope>>,
        entry: Entry,
    ) -> Option<SearchEvent> {
        let (file, dir) = shape(&entry);
        if !self.query.names.matches(&entry.name, dir)
            || !self.query.filters.admits(&entry, self.now)
        {
            return None;
        }
        let at = self.located(scope.as_deref(), &path);
        // An archive's entry is judged by its name.
        let guard = self.guard.map(|guard| {
            if scope.is_some() {
                guard.by_name()
            } else {
                guard
            }
        });
        if self.query.field {
            // Plugins read plain files only. A search with a condition and nothing to check it
            // with finds nothing, rather than everything.
            if !matches!(entry.kind, EntryKind::File) {
                return None;
            }
            // Neither a hit nor counted: nothing tells an agent that this file was in question.
            if let Some(guard) = guard
                && guard.refuses_off_thread(&path).await.is_some()
            {
                return None;
            }
            let folder = self.located(scope.as_deref(), path.parent()?);
            let check = self.field.as_mut()?;
            // On the heap: the walk's future is as large as its deepest call.
            match Box::pin(check.judge(&folder, &entry)).await {
                Verdict::Passes => {}
                Verdict::Fails => return None,
                Verdict::Unread(code) => {
                    self.stats.skipped += 1;
                    return Some(SearchEvent::Skipped { path: at, code });
                }
            }
        }
        if let Some(content) = &self.query.content {
            let link = matches!(entry.kind, EntryKind::Symlink { .. });
            if !file || (link && !self.query.follow_symlinks) {
                return None;
            }
            // A guarded file is never read, so neither its presence among the hits nor its
            // absence tells about its contents: it only counts as skipped.
            if let Some(guard) = guard
                && guard.refuses_off_thread(&path).await.is_some()
            {
                self.stats.skipped += 1;
                return Some(SearchEvent::Skipped {
                    path: at,
                    code: "sensitive_path",
                });
            }
            let vfs = scope.as_ref().map_or(&self.vfs, |scope| &scope.vfs);
            let scan = scan_file(&**vfs, &path, content, &mut self.buf, &self.cancel).await;
            match scan {
                Ok(Scan::Found) if !content.not_containing => {}
                Ok(Scan::Absent) if content.not_containing => {}
                Ok(_) => return None,
                Err(error) => {
                    self.stats.skipped += 1;
                    return Some(SearchEvent::Skipped {
                        path: at,
                        code: error.code(),
                    });
                }
            }
        }
        self.stats.hits += 1;
        Some(SearchEvent::Hit(SearchHit { path: at, entry }))
    }
}

/// Reads one file through `matcher`.
async fn scan_file(
    vfs: &dyn Vfs,
    path: &Path,
    matcher: &ContentMatcher,
    buf: &mut Vec<u8>,
    cancel: &SearchCancel,
) -> Result<Scan, VfsError> {
    let mut stream = vfs.open_read(path).await?;
    matcher
        .scan(&mut stream, buf, cancel)
        .await
        .map_err(|error| VfsError::from_io(error, path))
}
