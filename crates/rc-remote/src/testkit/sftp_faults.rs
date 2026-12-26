//! What the test server's SFTP does wrong (RC-130-82), set and lifted while it runs: a write that
//! breaks off after some bytes, a copy of its own that fails or takes its time (RC-130-87), and an
//! entry that belongs to somebody else - which no test that is not root can make on its disk.

use std::{
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use russh_sftp::protocol::{FileAttributes, StatusCode};

/// The faults of every session of one server; clones share them.
#[derive(Debug, Clone, Default)]
pub struct SftpFaults(Arc<Mutex<Faults>>);

#[derive(Debug, Default)]
struct Faults {
    cut: Option<(usize, StatusCode)>,
    foreign: Option<String>,
    writes: usize,
    /// Pieces of a server's own copy that still go well, and what the one after them is answered.
    copy: Option<(usize, StatusCode)>,
    copy_wait: Option<Duration>,
    pieces: Vec<(u64, u64)>,
    sent: u64,
    received: u64,
}

/// What a piece of a server's own copy meets.
pub(super) struct PieceFault {
    pub(super) wait: Option<Duration>,
    pub(super) answer: Option<StatusCode>,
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

    /// After `pieces` more, one piece of a `copy-data` is refused half done, as on a full disk
    /// (RC-130-87).
    pub fn refuse_copy_after(&self, pieces: usize) {
        self.faults().copy = Some((pieces, StatusCode::Failure));
    }

    /// After `pieces` more, one piece of a `copy-data` is answered as a lost connection, half done.
    pub fn lose_copy_after(&self, pieces: usize) {
        self.faults().copy = Some((pieces, StatusCode::ConnectionLost));
    }

    /// Every piece of a `copy-data` takes `wait` longer; zero lifts it.
    pub fn slow_copies(&self, wait: Duration) {
        self.faults().copy_wait = (!wait.is_zero()).then_some(wait);
    }

    /// The pieces the server was told to copy itself so far, each its offset and its length.
    #[must_use]
    pub fn pieces(&self) -> Vec<(u64, u64)> {
        self.faults().pieces.clone()
    }

    /// How many bytes of file contents crossed the line so far, read and written.
    #[must_use]
    pub fn contents(&self) -> (u64, u64) {
        let faults = self.faults();
        (faults.sent, faults.received)
    }

    /// Notes a piece and says what it meets.
    pub(super) fn piece(&self, offset: u64, length: u64) -> PieceFault {
        let mut faults = self.faults();
        faults.pieces.push((offset, length));
        let planned = faults.copy;
        let answer = match planned {
            Some((0, answer)) => {
                faults.copy = None;
                Some(answer)
            }
            Some((left, answer)) => {
                faults.copy = Some((left - 1, answer));
                None
            }
            None => None,
        };
        PieceFault {
            wait: faults.copy_wait,
            answer,
        }
    }

    /// `len` bytes of a file go to the client.
    pub(super) fn sent(&self, len: usize) {
        self.faults().sent += len as u64;
    }

    /// How many bytes of a write of `len` are kept and what it is answered, when it is to fail.
    pub(super) fn cut(&self, len: usize) -> Option<(usize, StatusCode)> {
        let mut faults = self.faults();
        faults.writes += 1;
        faults.received += len as u64;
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
