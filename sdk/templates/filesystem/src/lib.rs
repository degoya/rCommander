//! A file system plugin: a small tree of files held in memory, listed, read, written and cleared
//! from a panel of rCommander.
//!
//! What rCommander holds a file system to, so the plugin does not have to guess:
//!
//! - A path is the tree's own: absolute, `/`-separated, `/` the root, and made of names rCommander
//!   checked - never `.`, `..` or an empty one. No path of the person's machine is ever handed in.
//! - `list` answers at most 4096 entries a call and the cursor of the next batch. Names are checked
//!   again on the way out; what no file could be called is not shown.
//! - `read` fills the sink from its byte 0 on, front to back, with at most as many bytes as it was
//!   asked for. `write` reads its source front to back.
//! - Only what the manifest's `features` name is ever called.
//! - Calls come one after another. `read` and `write` may run as long as bytes move; a call that
//!   moves none ends at the plugin's time limit. A crash ends the store, and with it this tree.
//!
//! The logic is plain Rust over the shapes of `types.rs`; `src/guest.rs` translates it into the
//! contract.

pub mod types;

#[cfg(target_arch = "wasm32")]
mod guest;

use std::collections::BTreeMap;

use types::{Entry, Failure, FailureKind, Sink, Source};

/// The tree is full; `locales/en.json` has the texts of the codes.
pub const FULL: &str = "{{PLUGIN_ID}}.full";
/// A folder that is not empty.
pub const NOT_EMPTY: &str = "{{PLUGIN_ID}}.not_empty";
/// A folder where a file is needed, or the other way round.
pub const WRONG_KIND: &str = "{{PLUGIN_ID}}.wrong_kind";

/// The bytes the tree holds: a plugin has the memory its manifest asks for and no more.
pub const CAPACITY: u64 = 4 * 1024 * 1024;
/// The entries of one batch; rCommander takes at most 4096.
pub const BATCH: usize = 1000;
/// The most bytes one `read-at` or `write-at` moves.
const WINDOW: usize = 1024 * 1024;

enum Node {
    Folder,
    File(Vec<u8>),
}

/// The tree: every entry under its whole path.
pub struct Tree {
    nodes: BTreeMap<String, Node>,
}

impl Default for Tree {
    /// A tree with one file, so there is something to look at.
    fn default() -> Self {
        let welcome = b"Files copied here live in the plugin's memory.\n".to_vec();
        Self {
            nodes: BTreeMap::from([("/welcome.txt".to_owned(), Node::File(welcome))]),
        }
    }
}

/// The folder `path` lies in and its last name; `None` for the root.
fn split(path: &str) -> Option<(&str, &str)> {
    let (folder, name) = path.rsplit_once('/')?;
    (!name.is_empty()).then_some((if folder.is_empty() { "/" } else { folder }, name))
}

fn entry(name: &str, node: &Node) -> Entry {
    let size = match node {
        Node::Folder => None,
        Node::File(bytes) => Some(bytes.len() as u64),
    };
    Entry {
        name: name.to_owned(),
        folder: size.is_none(),
        size,
    }
}

impl Tree {
    fn node(&self, path: &str) -> Result<&Node, Failure> {
        self.nodes
            .get(path)
            .ok_or_else(|| Failure::of(FailureKind::NotFound))
    }

    /// `not-found` unless `path` is a folder.
    fn folder(&self, path: &str) -> Result<(), Failure> {
        if path == "/" || matches!(self.node(path)?, Node::Folder) {
            Ok(())
        } else {
            Err(Failure::coded(FailureKind::NotFound, WRONG_KIND))
        }
    }

    /// The contents of the folder `path` after the name `cursor`, at most [`BATCH`], and the
    /// cursor of the next batch.
    pub fn list(
        &self,
        path: &str,
        cursor: Option<&str>,
    ) -> Result<(Vec<Entry>, Option<String>), Failure> {
        self.folder(path)?;
        let mut entries: Vec<Entry> = self
            .nodes
            .iter()
            .filter_map(|(at, node)| {
                let (folder, name) = split(at)?;
                let wanted = folder == path && cursor.is_none_or(|last| name > last);
                wanted.then(|| entry(name, node))
            })
            .take(BATCH + 1)
            .collect();
        let more = entries.len() > BATCH;
        entries.truncate(BATCH);
        let next = entries
            .last()
            .filter(|_| more)
            .map(|last| last.name.clone());
        Ok((entries, next))
    }

    /// The entry at `path`; the root is always there.
    pub fn stat(&self, path: &str) -> Result<Entry, Failure> {
        if path == "/" {
            return Ok(entry("/", &Node::Folder));
        }
        let node = self.node(path)?;
        let name = split(path).map_or(path, |(_, name)| name);
        Ok(entry(name, node))
    }

    /// `length` bytes from `offset` into `out`, to the end without a `length`.
    pub fn read(
        &self,
        path: &str,
        offset: u64,
        length: Option<u64>,
        out: &mut impl Sink,
    ) -> Result<(), Failure> {
        let Node::File(bytes) = self.node(path)? else {
            return Err(Failure::coded(FailureKind::NotFound, WRONG_KIND));
        };
        let size = bytes.len() as u64;
        let from = offset.min(size);
        let to = length.map_or(size, |length| from.saturating_add(length).min(size));
        let mut written = 0;
        for window in bytes[from as usize..to as usize].chunks(WINDOW) {
            out.write_at(written, window)?;
            written += window.len() as u64;
        }
        Ok(())
    }

    /// Writes `src` to `path`; with `create_new` a taken name is `exists`, without it the old file
    /// is replaced once the new one is complete.
    pub fn write(
        &mut self,
        path: &str,
        create_new: bool,
        src: &mut impl Source,
    ) -> Result<(), Failure> {
        match self.nodes.get(path) {
            Some(Node::File(_)) if !create_new => {}
            Some(_) => return Err(Failure::of(FailureKind::Exists)),
            None => self.place(path)?,
        }
        let used: u64 = self
            .nodes
            .values()
            .map(|node| match node {
                Node::Folder => 0,
                Node::File(bytes) => bytes.len() as u64,
            })
            .sum();
        let room = CAPACITY.saturating_sub(used);
        if src.size() > room {
            return Err(Failure::coded(FailureKind::Io, FULL));
        }
        let mut bytes = Vec::new();
        loop {
            if src.should_stop() {
                return Err(Failure::of(FailureKind::Cancelled));
            }
            let window = src.read_at(bytes.len() as u64, WINDOW as u32)?;
            if window.is_empty() {
                break;
            }
            // A source may grow while it is read.
            if (bytes.len() + window.len()) as u64 > room {
                return Err(Failure::coded(FailureKind::Io, FULL));
            }
            bytes.extend_from_slice(&window);
        }
        self.nodes.insert(path.to_owned(), Node::File(bytes));
        Ok(())
    }

    /// Creates one folder.
    pub fn mkdir(&mut self, path: &str) -> Result<(), Failure> {
        if path == "/" || self.nodes.contains_key(path) {
            return Err(Failure::of(FailureKind::Exists));
        }
        self.place(path)?;
        self.nodes.insert(path.to_owned(), Node::Folder);
        Ok(())
    }

    /// Removes a file.
    pub fn remove_file(&mut self, path: &str) -> Result<(), Failure> {
        if matches!(self.node(path)?, Node::Folder) {
            return Err(Failure::coded(FailureKind::NotFound, WRONG_KIND));
        }
        self.nodes.remove(path);
        Ok(())
    }

    /// Removes an empty folder; rCommander empties it first.
    pub fn remove_dir(&mut self, path: &str) -> Result<(), Failure> {
        self.folder(path)?;
        if !self.list(path, None)?.0.is_empty() {
            return Err(Failure::coded(FailureKind::Other, NOT_EMPTY));
        }
        self.nodes.remove(path);
        Ok(())
    }

    /// Whether a new entry may appear at `path`: the folder around it is there.
    fn place(&self, path: &str) -> Result<(), Failure> {
        let (folder, _) = split(path).ok_or_else(|| Failure::of(FailureKind::NotFound))?;
        self.folder(folder)
    }
}

#[cfg(test)]
#[path = "lib_tests.rs"]
mod tests;
