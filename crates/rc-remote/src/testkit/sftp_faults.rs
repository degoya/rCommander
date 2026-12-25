//! What the test server's SFTP does wrong (RC-130-82), set and lifted while it runs: a write that
//! breaks off after some bytes, and an entry that belongs to somebody else - which no test that is
//! not root can make on its disk.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use russh_sftp::protocol::{FileAttributes, StatusCode};

/// The faults of every session of one server; clones share them.
#[derive(Debug, Clone, Default)]
pub struct SftpFaults(Arc<Mutex<Faults>>);

#[derive(Debug, Default)]
struct Faults {
    cut: Option<(usize, StatusCode)>,
    foreign: Option<String>,
    writes: usize,
}

impl SftpFaults {
    /// The next write keeps its first `kept` bytes and is answered as a lost connection.
    pub fn lose_next_write_after(&self, kept: usize) {
        self.faults().cut = Some((kept, StatusCode::ConnectionLost));
    }

    /// The next write keeps its first `kept` bytes and is refused, as on a full disk.
    pub fn refuse_next_write_after(&self, kept: usize) {
        self.faults().cut = Some((kept, StatusCode::Failure));
    }

    /// The entry at the server's path `path` belongs to another user; `None` lifts it.
    pub fn foreign(&self, path: Option<&str>) {
        self.faults().foreign = path.map(str::to_owned);
    }

    /// How many writes came so far, the failed ones included.
    #[must_use]
    pub fn writes(&self) -> usize {
        self.faults().writes
    }

    /// How many bytes of a write of `len` are kept and what it is answered, when it is to fail.
    pub(super) fn cut(&self, len: usize) -> Option<(usize, StatusCode)> {
        let mut faults = self.faults();
        faults.writes += 1;
        let (kept, answer) = faults.cut.take()?;
        Some((kept.min(len), answer))
    }

    /// Gives `attrs` of `path` the other owner.
    pub(super) fn own(&self, path: &str, attrs: &mut FileAttributes) {
        if self.faults().foreign.as_deref() == Some(path) {
            attrs.uid = Some(attrs.uid.unwrap_or_default().wrapping_add(1));
        }
    }

    fn faults(&self) -> MutexGuard<'_, Faults> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
