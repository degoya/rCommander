//! What the test server's SFTP subsystem was asked (RC-120-27): a test counts the requests a
//! step costs - `stat /a.txt`, `setstat /a.txt`, `open /a.txt`, `close` - instead of guessing at
//! them. Reads, writes and listing blocks are data, not noted.

use std::sync::{Arc, Mutex, PoisonError};

/// The requests of every session of one server, in the order they arrived; clones share them.
#[derive(Debug, Clone, Default)]
pub struct SftpRequests(Arc<Mutex<Vec<String>>>);

impl SftpRequests {
    /// Notes the request `kind` on `path` (empty for one on a handle).
    pub(super) fn note(&self, kind: &str, path: &str) {
        let line = if path.is_empty() {
            kind.to_owned()
        } else {
            format!("{kind} {path}")
        };
        self.lines().push(line);
    }

    /// Every request so far, `<kind> <path>` or `<kind>`.
    #[must_use]
    pub fn all(&self) -> Vec<String> {
        self.lines().clone()
    }

    /// How many requests so far were exactly `line`.
    #[must_use]
    pub fn count(&self, line: &str) -> usize {
        self.lines().iter().filter(|seen| *seen == line).count()
    }

    /// Forgets what came so far: a test counts from here.
    pub fn clear(&self) {
        self.lines().clear();
    }

    fn lines(&self) -> std::sync::MutexGuard<'_, Vec<String>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
