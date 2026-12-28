//! Virtual files written into a folder of ours: all of them, or nothing. The folder is made here
//! and removed again with everything in it when a file fails or the person cancels, so no half file
//! is ever offered to a copy. What a file may hold is bounded by the sizes stated for it, and one
//! that ends anywhere else is not taken.

use std::{
    collections::HashSet,
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
};

use super::{Contents, Extent, Item, ListError, OpenError, Source};

/// The most bytes read for a file nobody states a size for.
pub const MAX_UNSTATED: u64 = 4 * 1024 * 1024 * 1024;
const BUFFER: usize = 128 * 1024;

/// How far a transfer is, and whether it is to stop: shared by the window and the thread.
#[derive(Debug, Default)]
pub struct Progress {
    files: AtomicU64,
    of: AtomicU64,
    bytes: AtomicU64,
    cancelled: AtomicBool,
}

impl Progress {
    /// The files done, how many there are (0 until the list was read) and the bytes read.
    pub fn now(&self) -> (u64, u64, u64) {
        let read = |value: &AtomicU64| value.load(Ordering::Relaxed);
        (read(&self.files), read(&self.of), read(&self.bytes))
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }

    fn go_on(&self) -> Result<(), StoreError> {
        if self.cancelled.load(Ordering::Relaxed) {
            return Err(StoreError::Cancelled);
        }
        Ok(())
    }
}

/// The files written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stored {
    /// The entries right in the folder: files, and folders with what is in them.
    pub paths: Vec<PathBuf>,
    /// How many entries were left out: for their name, or for having no bytes to copy.
    pub refused: usize,
}

/// Why nothing was written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoreError {
    Cancelled,
    /// The source gave no list.
    NoList,
    TooMany,
    /// The source did not hand over this file, or not whole.
    Source(String),
    /// This file did not have the size stated for it.
    Size(String),
    /// Our folder could not be written: the code of the error.
    Folder(&'static str),
}

/// Writes the files of `source` into the new folder `folder`; `mark` sees each one once it is
/// whole. Blocks: run on a thread of its own.
pub fn store(
    source: &dyn Source,
    folder: &Path,
    progress: &Progress,
    mark: &dyn Fn(&Path),
) -> Result<Stored, StoreError> {
    let stored = write_all(source, folder, progress, mark);
    if stored.is_err() {
        // Every file in it is closed. What a virus check still holds goes with the session folder.
        let _ = fs::remove_dir_all(folder);
    }
    stored
}

fn write_all(
    source: &dyn Source,
    folder: &Path,
    progress: &Progress,
    mark: &dyn Fn(&Path),
) -> Result<Stored, StoreError> {
    progress.go_on()?;
    let listing = source.listing().map_err(|error| match error {
        ListError::Unreadable => StoreError::NoList,
        ListError::TooMany => StoreError::TooMany,
    })?;
    let files = listing.items.iter().filter(|item| !item.folder).count();
    progress.of.store(files as u64, Ordering::Relaxed);
    fs::create_dir(folder).map_err(|error| failed(error, folder))?;
    let mut refused = listing.refused;
    let mut paths = Vec::new();
    let mut seen = HashSet::new();
    for item in &listing.items {
        progress.go_on()?;
        let path = folder.join(&item.path);
        if item.folder {
            fs::create_dir_all(&path).map_err(|error| failed(error, &path))?;
        } else {
            match source.open(item) {
                Ok(contents) => write_file(contents, item, &path, progress)?,
                Err(OpenError::OtherForm) => {
                    refused += 1;
                    continue;
                }
                Err(OpenError::Failed) => return Err(StoreError::Source(name(item))),
            }
            mark(&path);
            // After the mark, whose stream counts as a change of the file. A time the disk does
            // not take costs the time only.
            if let Some(modified) = item.modified {
                let _ = fs::File::options()
                    .write(true)
                    .open(&path)
                    .and_then(|file| file.set_modified(modified));
            }
            progress.files.fetch_add(1, Ordering::Relaxed);
        }
        if let Some(first) = item.path.iter().next()
            && seen.insert(first.to_string_lossy().to_lowercase())
        {
            paths.push(folder.join(first));
        }
    }
    progress.go_on()?;
    Ok(Stored { paths, refused })
}

/// The bytes `contents` may have: the most that are read, and the sizes one of which it must have
/// (none: whatever it ends with).
fn bounds(extent: Extent, stated: Option<u64>) -> Option<(u64, Vec<u64>)> {
    match (extent, stated) {
        (Extent::Block(len), Some(stated)) => (stated <= len).then(|| (stated, vec![stated])),
        (Extent::Block(len), None) => Some((len, vec![len])),
        (Extent::Stream(own), stated) => {
            // A stream that cannot tell its size says 0 as often as it fails.
            let own = own.filter(|&own| own > 0);
            let sizes: Vec<u64> = stated.into_iter().chain(own).collect();
            Some((sizes.iter().copied().max().unwrap_or(MAX_UNSTATED), sizes))
        }
    }
}

fn write_file(
    contents: Contents<'_>,
    item: &Item,
    path: &Path,
    progress: &Progress,
) -> Result<(), StoreError> {
    let Contents { mut reader, extent } = contents;
    let (most, sizes) = bounds(extent, item.size).ok_or_else(|| StoreError::Size(name(item)))?;
    if let Some(above) = path.parent() {
        fs::create_dir_all(above).map_err(|error| failed(error, above))?;
    }
    let mut file = fs::File::create_new(path).map_err(|error| failed(error, path))?;
    let mut buffer = vec![0; BUFFER];
    let mut written = 0_u64;
    loop {
        progress.go_on()?;
        // A block's end is where the list says, its padding is not read; a stream is asked for one
        // byte more than it may have.
        let ends = matches!(extent, Extent::Block(_));
        let left = (most - written).saturating_add(u64::from(!ends));
        let want = usize::try_from(left).unwrap_or(BUFFER).min(BUFFER);
        if want == 0 {
            break;
        }
        let count = match reader.read(&mut buffer[..want]) {
            Ok(0) => break,
            Ok(count) => count,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => return Err(StoreError::Source(name(item))),
        };
        written += count as u64;
        if written > most {
            return Err(StoreError::Size(name(item)));
        }
        file.write_all(&buffer[..count])
            .map_err(|error| failed(error, path))?;
        progress.bytes.fetch_add(count as u64, Ordering::Relaxed);
    }
    if !sizes.is_empty() && !sizes.contains(&written) {
        return Err(StoreError::Size(name(item)));
    }
    Ok(())
}

fn name(item: &Item) -> String {
    item.path.display().to_string()
}

fn failed(error: io::Error, path: &Path) -> StoreError {
    StoreError::Folder(rc_vfs::VfsError::from_io(error, path).code())
}

#[cfg(test)]
#[path = "store_tests.rs"]
mod tests;
