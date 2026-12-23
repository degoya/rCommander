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
//! - A copy may be cut off: `write` keeps what arrived, and rCommander goes on with `append`.
//! - A question (`ask`) may come to nobody - a copy in the background, an MCP client: the call has
//!   to end well without an answer.
//! - Calls come one after another. `read` and `write` may run as long as bytes move; a call that
//!   moves none ends at the plugin's time limit. A crash ends the store, and with it this tree.
//!
//! The logic is plain Rust over the shapes of `types.rs`; `src/guest.rs` translates it into the
//! contract.

pub mod types;

#[cfg(target_arch = "wasm32")]
mod guest;

use std::collections::BTreeMap;

use types::{Ask, Entry, Failure, FailureKind, Sink, Source, WriteMode};

/// The tree is full; `locales/en.json` has the texts of the codes.
pub const FULL: &str = "{{PLUGIN_ID}}.full";
/// A folder that is not empty.
pub const NOT_EMPTY: &str = "{{PLUGIN_ID}}.not_empty";
/// A folder where a file is needed, or the other way round.
pub const WRONG_KIND: &str = "{{PLUGIN_ID}}.wrong_kind";
/// A folder moved into itself.
pub const INTO_ITSELF: &str = "{{PLUGIN_ID}}.into_itself";
/// The contract's own code, whose text rCommander has: another version of the file is there than the
/// one a call was for.
pub const VERSION_CHANGED: &str = "version.changed";
/// The question whether the tree may grow.
pub const ENLARGE: &str = "{{PLUGIN_ID}}.enlarge";

/// The bytes the tree holds without asking.
pub const CAPACITY: u64 = 4 * 1024 * 1024;
/// The bytes it holds once the person allowed it: a plugin has the memory its manifest asks for
/// (`[limits] memory_bytes`, 64 MiB without one) and no more.
pub const MAX_CAPACITY: u64 = 2 * CAPACITY;
/// The entries of one batch; rCommander takes at most 4096.
pub const BATCH: usize = 1000;
/// The most bytes one `read-at` or `write-at` moves.
const WINDOW: usize = 1024 * 1024;

struct Node {
    /// `None` for a folder.
    contents: Option<Vec<u8>>,
    /// Unknown until rCommander sets it.
    modified: Option<String>,
    /// The number of the write that made the contents: what tells this version from the next.
    written: u64,
}

impl Node {
    fn new(contents: Option<Vec<u8>>) -> Self {
        Self {
            contents,
            modified: None,
            written: 0,
        }
    }

    fn size(&self) -> Option<u64> {
        self.contents.as_ref().map(|bytes| bytes.len() as u64)
    }
}

/// The tree: every entry under its whole path.
pub struct Tree {
    nodes: BTreeMap<String, Node>,
    capacity: u64,
    /// The writes so far.
    writes: u64,
    /// Chance that tells this tree's versions from those of one before it.
    salt: String,
}

impl Default for Tree {
    /// A tree with one file, so there is something to look at.
    fn default() -> Self {
        let welcome = b"Files copied here live in the plugin's memory.\n".to_vec();
        Self {
            nodes: BTreeMap::from([("/welcome.txt".to_owned(), Node::new(Some(welcome)))]),
            capacity: CAPACITY,
            writes: 0,
            salt: String::new(),
        }
    }
}

/// The folder `path` lies in and its last name; `None` for the root.
fn split(path: &str) -> Option<(&str, &str)> {
    let (folder, name) = path.rsplit_once('/')?;
    (!name.is_empty()).then_some((if folder.is_empty() { "/" } else { folder }, name))
}

fn entry(name: &str, node: &Node) -> Entry {
    Entry {
        name: name.to_owned(),
        folder: node.contents.is_none(),
        size: node.size(),
        modified: node.modified.clone(),
    }
}

/// Appends what `src` holds to `bytes`, which may grow to `room`.
fn fill(bytes: &mut Vec<u8>, src: &mut impl Source, room: u64) -> Result<(), Failure> {
    let mut offset = 0;
    loop {
        if src.should_stop() {
            return Err(Failure::of(FailureKind::Cancelled));
        }
        let window = src.read_at(offset, WINDOW as u32)?;
        if window.is_empty() {
            return Ok(());
        }
        // A source may grow while it is read.
        if (bytes.len() + window.len()) as u64 > room {
            return Err(Failure::coded(FailureKind::Io, FULL));
        }
        bytes.extend_from_slice(&window);
        offset += window.len() as u64;
    }
}

impl Tree {
    /// The first tree of a store, whose versions start with `chance`.
    pub fn salted(chance: &[u8]) -> Self {
        Self {
            salt: chance.iter().map(|byte| format!("{byte:02x}")).collect(),
            ..Self::default()
        }
    }

    /// The version of the file at `path`: another one after every write, also of the same text in
    /// the same second. A tree that cannot tell answers `None`, and rCommander goes by size and time.
    pub fn version(&self, path: &str) -> Result<Option<String>, Failure> {
        if path == "/" {
            return Ok(None);
        }
        let node = self.node(path)?;
        let file = node.contents.is_some();
        Ok(file.then(|| format!("{}-{}", self.salt, node.written)))
    }

    /// Whether `path` is still `version`: asked first by every call that is for one version. Calls
    /// come one after another, so nothing gets in between; a tree that others write to as well has
    /// to compare and act in one step.
    pub fn still(&self, path: &str, version: &str) -> Result<(), Failure> {
        if self.version(path)?.as_deref() == Some(version) {
            Ok(())
        } else {
            Err(Failure::coded(FailureKind::Io, VERSION_CHANGED))
        }
    }

    fn node(&self, path: &str) -> Result<&Node, Failure> {
        self.nodes
            .get(path)
            .ok_or_else(|| Failure::of(FailureKind::NotFound))
    }

    /// `not-found` unless `path` is a folder.
    fn folder(&self, path: &str) -> Result<(), Failure> {
        if path == "/" || self.node(path)?.contents.is_none() {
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
            return Ok(entry("/", &Node::new(None)));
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
        let Some(bytes) = &self.node(path)?.contents else {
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

    /// Writes `src` to `path`. What arrived stays when the call ends early: rCommander writes
    /// under another name first, goes on there with `Append`, and renames the file once it is whole.
    pub fn write(
        &mut self,
        path: &str,
        mode: WriteMode,
        src: &mut impl Source,
        ask: &mut impl Ask,
    ) -> Result<(), Failure> {
        let mut bytes = match (self.nodes.get(path).map(|node| &node.contents), mode) {
            (None, WriteMode::Append) => return Err(Failure::of(FailureKind::NotFound)),
            (None, _) => {
                self.place(path)?;
                Vec::new()
            }
            (Some(Some(_)), WriteMode::Truncate) => Vec::new(),
            (Some(Some(old)), WriteMode::Append) => old.clone(),
            (Some(_), _) => return Err(Failure::of(FailureKind::Exists)),
        };
        let others = self.used(Some(path));
        let needed = src
            .size()
            .saturating_add(others)
            .saturating_add(bytes.len() as u64);
        if needed > self.capacity {
            let size = needed.div_ceil(WINDOW as u64).to_string();
            // Asked only when the answer helps. Nobody there to answer is a no.
            if needed > MAX_CAPACITY || !ask.confirm(ENLARGE, &[("size", size.as_str())]) {
                return Err(Failure::coded(FailureKind::Io, FULL));
            }
            self.capacity = MAX_CAPACITY;
        }
        let written = fill(&mut bytes, src, self.capacity - others);
        self.writes += 1;
        let mut node = Node::new(Some(bytes));
        node.written = self.writes;
        self.nodes.insert(path.to_owned(), node);
        written
    }

    /// Moves `old`, a folder with everything in it, to `new`; `replace` lets a file take the place
    /// of a file.
    pub fn rename(&mut self, old: &str, new: &str, replace: bool) -> Result<(), Failure> {
        let folder = self.node(old)?.contents.is_none();
        let below = format!("{old}/");
        if old == new {
            return Ok(());
        }
        if folder && new.starts_with(&below) {
            return Err(Failure::coded(FailureKind::Other, INTO_ITSELF));
        }
        match self.nodes.get(new) {
            None => self.place(new)?,
            Some(taken) if replace && !folder && taken.contents.is_some() => {}
            Some(_) => return Err(Failure::of(FailureKind::Exists)),
        }
        let moved: Vec<String> = self
            .nodes
            .keys()
            .filter(|at| at.as_str() == old || at.starts_with(&below))
            .cloned()
            .collect();
        for from in moved {
            if let Some(node) = self.nodes.remove(&from) {
                let to = format!("{new}{}", &from[old.len()..]);
                self.nodes.insert(to, node);
            }
        }
        Ok(())
    }

    /// Keeps the time as it is given: a copy sets the one of its original.
    pub fn set_mtime(&mut self, path: &str, modified: String) -> Result<(), Failure> {
        let node = self.nodes.get_mut(path);
        node.ok_or_else(|| Failure::of(FailureKind::NotFound))?
            .modified = Some(modified);
        Ok(())
    }

    /// The bytes that still fit, once the person allows the tree to grow.
    pub fn free(&self) -> u64 {
        MAX_CAPACITY.saturating_sub(self.used(None))
    }

    /// The bytes of every file but the one at `except`.
    fn used(&self, except: Option<&str>) -> u64 {
        self.nodes
            .iter()
            .filter(|(at, _)| Some(at.as_str()) != except)
            .filter_map(|(_, node)| node.size())
            .sum()
    }

    /// Creates one folder.
    pub fn mkdir(&mut self, path: &str) -> Result<(), Failure> {
        if path == "/" || self.nodes.contains_key(path) {
            return Err(Failure::of(FailureKind::Exists));
        }
        self.place(path)?;
        self.nodes.insert(path.to_owned(), Node::new(None));
        Ok(())
    }

    /// Removes a file.
    pub fn remove_file(&mut self, path: &str) -> Result<(), Failure> {
        if self.node(path)?.contents.is_none() {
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
