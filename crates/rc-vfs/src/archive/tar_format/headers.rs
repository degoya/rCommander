//! What the headers of a tar entry may take. The tar reader reads a long name, a PAX record and
//! the map of a sparse file into memory whole, each as large as its header states; the reader
//! beneath it lets only [`ArchiveLimits::max_header_bytes`] through between the contents of one
//! entry and those of the next.
//!
//! [`ArchiveLimits::max_header_bytes`]: crate::ArchiveLimits::max_header_bytes

use std::{
    cell::Cell,
    io::{self, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    rc::Rc,
};

use crate::archive::safety::limit;

/// A tar's block: contents are padded to it.
const BLOCK: u64 = 512;

/// Where the reader of a tar is and how far it may read; shared with the [`Metered`] reader the
/// archive owns.
#[derive(Clone)]
pub(super) struct HeaderRoom {
    /// Bytes headers may take between two contents.
    most: u64,
    position: Rc<Cell<u64>>,
    until: Rc<Cell<u64>>,
}

impl HeaderRoom {
    /// Room for the headers of the first entry.
    pub(super) fn new(most: u64) -> Self {
        Self {
            most,
            position: Rc::new(Cell::new(0)),
            until: Rc::new(Cell::new(most)),
        }
    }

    /// The headers of an entry are read, its `stored` bytes of contents come next: room for
    /// those and for the headers after them.
    pub(super) fn passed(&self, stored: u64) {
        let contents = stored.checked_next_multiple_of(BLOCK).unwrap_or(u64::MAX);
        let until = self.position.get().saturating_add(contents);
        self.until.set(until.saturating_add(self.most));
    }
}

/// The bytes of a tar, as far as its [`HeaderRoom`] goes.
pub(super) struct Metered<R> {
    inner: R,
    room: HeaderRoom,
    path: PathBuf,
}

impl<R> Metered<R> {
    pub(super) fn new(inner: R, room: &HeaderRoom, path: &Path) -> Self {
        Self {
            inner,
            room: room.clone(),
            path: path.to_path_buf(),
        }
    }
}

impl<R: Read> Read for Metered<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let position = self.room.position.get();
        let left = self.room.until.get().saturating_sub(position);
        if left == 0 && !buf.is_empty() {
            return Err(limit(&self.path, "entry headers").into_io());
        }
        let most = buf.len().min(usize::try_from(left).unwrap_or(usize::MAX));
        let read = self.inner.read(&mut buf[..most])?;
        self.room.position.set(position.saturating_add(read as u64));
        Ok(read)
    }
}

impl<R: Seek> Seek for Metered<R> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let position = self.inner.seek(to)?;
        self.room.position.set(position);
        Ok(position)
    }
}
