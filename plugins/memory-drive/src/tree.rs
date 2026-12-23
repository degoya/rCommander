//! The drive: every entry under its whole path, in the order of the paths, so a folder's contents
//! are one range and a listing goes on after the last name it answered.

use std::{collections::BTreeMap, ops::Bound};

use rc_plugin_kit::types::{Failure, FailureKind, Sink, Source};

use crate::{
    codes,
    path::{prefix, split, valid_name},
    time::rfc3339,
};

/// The bytes the drive holds.
pub const CAPACITY: u64 = 32 * 1024 * 1024;
/// The files and folders it holds.
pub const MAX_ENTRIES: usize = 10_000;
/// The entries of one batch of a listing; the contract allows 4096.
pub const BATCH: usize = 1000;
/// The most bytes one `read-at` or `write-at` moves.
const WINDOW: usize = 1024 * 1024;

/// The contract's own code for a call of one version while another is there; rCommander has its text.
pub const VERSION_CHANGED: &str = "version.changed";

/// How `write` opens its target.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Mode {
    CreateNew,
    Truncate,
    Append,
}

/// One entry as `list` and `stat` answer it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Entry {
    pub name: String,
    pub folder: bool,
    /// The bytes of a file.
    pub size: Option<u64>,
    pub modified: String,
    pub attributes: u32,
}

/// The contents of a file in blocks of at most [`WINDOW`]: it grows without being copied.
#[derive(Debug, Default)]
struct Contents {
    blocks: Vec<Vec<u8>>,
    size: u64,
}

impl Contents {
    fn push(&mut self, bytes: Vec<u8>) {
        self.size += bytes.len() as u64;
        match self.blocks.last_mut() {
            Some(last) if last.len() + bytes.len() <= WINDOW => last.extend_from_slice(&bytes),
            _ => self.blocks.push(bytes),
        }
    }
}

#[derive(Debug)]
struct Node {
    /// `None` for a folder.
    contents: Option<Contents>,
    modified: String,
    attributes: u32,
    /// The number of the write that made the contents; it goes along with a rename.
    written: u64,
}

/// One drive.
#[derive(Debug, Default)]
pub struct Tree {
    nodes: BTreeMap<String, Node>,
    used: u64,
    /// The writes so far.
    writes: u64,
    /// Tells this drive's versions from an earlier drive's, which counted from 1 as well.
    salt: String,
}

fn not_found() -> Failure {
    Failure::of(FailureKind::NotFound)
}

fn exists() -> Failure {
    Failure::of(FailureKind::Exists)
}

fn full() -> Failure {
    Failure::coded(FailureKind::Io, codes::FULL)
}

impl Tree {
    /// An empty drive whose versions start with `chance`.
    #[must_use]
    pub fn salted(chance: &[u8]) -> Self {
        Self {
            salt: chance.iter().map(|byte| format!("{byte:02x}")).collect(),
            ..Self::default()
        }
    }

    /// The version of the file `path`, another one after every write; `None` for a folder.
    ///
    /// # Errors
    ///
    /// `not-found`.
    pub fn version(&self, path: &str) -> Result<Option<String>, Failure> {
        if path == "/" {
            return Ok(None);
        }
        let node = self.node(path)?;
        let file = node.contents.is_some();
        Ok(file.then(|| format!("{}-{}", self.salt, node.written)))
    }

    /// Whether `path` is `version`: asked before each call that is for one version. Nothing gets in
    /// between, as the calls of a store come one after another.
    ///
    /// # Errors
    ///
    /// `not-found`, `io` with [`VERSION_CHANGED`].
    pub fn still(&self, path: &str, version: &str) -> Result<(), Failure> {
        if self.version(path)?.as_deref() == Some(version) {
            Ok(())
        } else {
            Err(Failure::coded(FailureKind::Io, VERSION_CHANGED))
        }
    }

    /// The entries of the folder `path` after the name `cursor`, at most [`BATCH`], and the cursor
    /// of the next batch. A folder changed in between is listed as it is by then.
    ///
    /// # Errors
    ///
    /// `not-found`, also for a file.
    pub fn list(
        &self,
        path: &str,
        cursor: Option<&str>,
    ) -> Result<(Vec<Entry>, Option<String>), Failure> {
        if path != "/" && self.node(path)?.contents.is_some() {
            return Err(Failure::coded(FailureKind::NotFound, codes::WRONG_KIND));
        }
        let prefix = prefix(path);
        let from = format!("{prefix}{}", cursor.unwrap_or_default());
        let mut children = self
            .nodes
            .range::<str, _>((Bound::Excluded(from.as_str()), Bound::Unbounded))
            .take_while(|(at, _)| at.starts_with(&prefix))
            // Not what lies in the folders below.
            .filter(|(at, _)| !at[prefix.len()..].contains('/'));
        let entries: Vec<Entry> = children
            .by_ref()
            .take(BATCH)
            .map(|(at, node)| entry(&at[prefix.len()..], node))
            .collect();
        let next = children
            .next()
            .and_then(|_| entries.last())
            .map(|last| last.name.clone());
        Ok((entries, next))
    }

    /// # Errors
    ///
    /// `not-found`.
    pub fn stat(&self, path: &str) -> Result<Entry, Failure> {
        if path == "/" {
            return Ok(Entry {
                name: "/".to_owned(),
                folder: true,
                size: None,
                modified: rfc3339(0),
                attributes: 0,
            });
        }
        let node = self.node(path)?;
        let name = split(path).map_or(path, |(_, name)| name);
        Ok(entry(name, node))
    }

    /// `length` bytes from `offset` into `out`, whose first byte is the one at `offset`; fewer when
    /// the file ends before.
    ///
    /// # Errors
    ///
    /// `not-found`, also for a folder, or what `out` answers.
    pub fn read(
        &self,
        path: &str,
        offset: u64,
        length: Option<u64>,
        out: &mut impl Sink,
    ) -> Result<(), Failure> {
        let contents = self
            .node(path)?
            .contents
            .as_ref()
            .ok_or_else(|| Failure::coded(FailureKind::NotFound, codes::WRONG_KIND))?;
        let end = length.map_or(contents.size, |length| {
            offset.saturating_add(length).min(contents.size)
        });
        // Where the block starts in the file, and how much of `out` is written.
        let (mut start, mut written) = (0_u64, 0_u64);
        for block in &contents.blocks {
            let after = start + block.len() as u64;
            let (from, to) = (offset.max(start), end.min(after));
            if from < to {
                let part = &block[(from - start) as usize..(to - start) as usize];
                out.write_at(written, part)?;
                written += part.len() as u64;
            }
            start = after;
        }
        Ok(())
    }

    /// Writes `src` to `path`; `now` in seconds since 1970. A file it replaces is gone from the
    /// first byte on.
    ///
    /// # Errors
    ///
    /// `exists` for a taken name in the mode [`Mode::CreateNew`] and for a folder, `not-found`
    /// for a missing folder and in the mode [`Mode::Append`] for a missing file, `io` with
    /// [`codes::FULL`] when it does not fit, `cancelled`. What was written until then stays.
    pub fn write(
        &mut self,
        path: &str,
        mode: Mode,
        src: &mut impl Source,
        now: u64,
    ) -> Result<(), Failure> {
        let replaced = match (self.nodes.get(path), mode) {
            (None, Mode::Append) => return Err(not_found()),
            (None, _) => {
                self.new_name(path)?;
                0
            }
            (Some(_), Mode::CreateNew) => return Err(exists()),
            (Some(node), _) => {
                let Some(contents) = &node.contents else {
                    return Err(Failure::coded(FailureKind::Exists, codes::WRONG_KIND));
                };
                if mode == Mode::Append {
                    0
                } else {
                    contents.size
                }
            }
        };
        if src.size() > self.free() + replaced {
            return Err(full());
        }
        self.used -= replaced;
        self.writes += 1;
        if mode != Mode::Append {
            let attributes = self.nodes.get(path).map_or(0, |node| node.attributes);
            let node = Node {
                contents: Some(Contents::default()),
                modified: rfc3339(now),
                attributes,
                written: self.writes,
            };
            self.nodes.insert(path.to_owned(), node);
        } else if let Some(node) = self.nodes.get_mut(path) {
            node.written = self.writes;
        }
        let mut offset = 0;
        loop {
            if src.should_stop() {
                return Err(Failure::of(FailureKind::Cancelled));
            }
            let bytes = src.read_at(offset, WINDOW as u32)?;
            if bytes.is_empty() {
                break;
            }
            let length = bytes.len() as u64;
            // A source may grow while it is read.
            if length > self.free() {
                return Err(full());
            }
            let Some(Node {
                contents: Some(contents),
                modified,
                ..
            }) = self.nodes.get_mut(path)
            else {
                return Err(not_found());
            };
            contents.push(bytes);
            *modified = rfc3339(now);
            self.used += length;
            offset += length;
        }
        Ok(())
    }

    /// Moves `old`, a folder with everything in it, to `new`.
    ///
    /// # Errors
    ///
    /// `not-found`; `exists` for a taken `new` unless `replace` puts a file in the place of a file;
    /// `bad-data` for a name the drive does not take and a folder moved into itself.
    pub fn rename(&mut self, old: &str, new: &str, replace: bool) -> Result<(), Failure> {
        let folder = self.node(old)?.contents.is_none();
        if old == new {
            return Ok(());
        }
        if folder && new.starts_with(&prefix(old)) {
            return Err(Failure::bad(codes::INTO_ITSELF));
        }
        match self.nodes.get(new) {
            None => self.free_name(new)?,
            Some(taken) => {
                let Some(contents) = taken.contents.as_ref().filter(|_| replace && !folder) else {
                    return Err(exists());
                };
                self.used -= contents.size;
            }
        }
        let below = prefix(old);
        let moved: Vec<String> = self
            .nodes
            .range::<str, _>((Bound::Included(below.as_str()), Bound::Unbounded))
            .take_while(|(at, _)| at.starts_with(&below))
            .map(|(at, _)| at.clone())
            .chain([old.to_owned()])
            .collect();
        for from in moved {
            if let Some(node) = self.nodes.remove(&from) {
                self.nodes
                    .insert(format!("{new}{}", &from[old.len()..]), node);
            }
        }
        Ok(())
    }

    /// # Errors
    ///
    /// `exists`, `not-found` for a missing folder around it, `bad-data` for a name the drive does
    /// not take, `io` with [`codes::FULL`].
    pub fn mkdir(&mut self, path: &str, now: u64) -> Result<(), Failure> {
        if path == "/" || self.nodes.contains_key(path) {
            return Err(exists());
        }
        self.new_name(path)?;
        let node = Node {
            contents: None,
            modified: rfc3339(now),
            attributes: 0,
            written: 0,
        };
        self.nodes.insert(path.to_owned(), node);
        Ok(())
    }

    /// # Errors
    ///
    /// `not-found`, also for a folder.
    pub fn remove_file(&mut self, path: &str) -> Result<(), Failure> {
        let Some(contents) = &self.node(path)?.contents else {
            return Err(Failure::coded(FailureKind::NotFound, codes::WRONG_KIND));
        };
        let size = contents.size;
        self.nodes.remove(path);
        self.used -= size;
        Ok(())
    }

    /// # Errors
    ///
    /// `not-found`, also for a file; `other` with [`codes::NOT_EMPTY`].
    pub fn remove_dir(&mut self, path: &str) -> Result<(), Failure> {
        if self.node(path)?.contents.is_some() {
            return Err(Failure::coded(FailureKind::NotFound, codes::WRONG_KIND));
        }
        let (inside, _) = self.list(path, None)?;
        if !inside.is_empty() {
            return Err(Failure::coded(FailureKind::Other, codes::NOT_EMPTY));
        }
        self.nodes.remove(path);
        Ok(())
    }

    /// `modified` is kept as it is given: the contract's time.
    ///
    /// # Errors
    ///
    /// `not-found`, also for the root, which has no time.
    pub fn set_mtime(&mut self, path: &str, modified: String) -> Result<(), Failure> {
        self.nodes.get_mut(path).ok_or_else(not_found)?.modified = modified;
        Ok(())
    }

    /// Keeps the attributes; the drive itself follows none of them.
    ///
    /// # Errors
    ///
    /// `not-found`, also for the root.
    pub fn set_attributes(&mut self, path: &str, attributes: u32) -> Result<(), Failure> {
        self.nodes.get_mut(path).ok_or_else(not_found)?.attributes = attributes;
        Ok(())
    }

    /// The bytes that still fit.
    #[must_use]
    pub fn free(&self) -> u64 {
        CAPACITY - self.used
    }

    fn node(&self, path: &str) -> Result<&Node, Failure> {
        self.nodes.get(path).ok_or_else(not_found)
    }

    /// Whether an entry may appear at `path`, which is not taken: its folder is there and its name
    /// one the drive takes.
    fn free_name(&self, path: &str) -> Result<(), Failure> {
        let (folder, name) = split(path).ok_or_else(|| Failure::bad(codes::NAME))?;
        if !valid_name(name) {
            return Err(Failure::bad(codes::NAME));
        }
        if folder != "/" && self.node(folder)?.contents.is_some() {
            return Err(Failure::coded(FailureKind::NotFound, codes::WRONG_KIND));
        }
        Ok(())
    }

    /// [`Self::free_name`] for one entry more.
    fn new_name(&self, path: &str) -> Result<(), Failure> {
        self.free_name(path)?;
        if self.nodes.len() >= MAX_ENTRIES {
            return Err(full());
        }
        Ok(())
    }
}

fn entry(name: &str, node: &Node) -> Entry {
    Entry {
        name: name.to_owned(),
        folder: node.contents.is_none(),
        size: node.contents.as_ref().map(|contents| contents.size),
        modified: node.modified.clone(),
        attributes: node.attributes,
    }
}

#[cfg(test)]
#[path = "tree_tests.rs"]
mod tests;
