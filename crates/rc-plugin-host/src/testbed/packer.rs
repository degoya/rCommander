//! The test bed of the packer world (RC-120-40): packers that list, extract and pack, and ones
//! that crash in the middle of an entry, never end their listing, lie about a size or ask for
//! what they were not given - written as WebAssembly text like the viewer's bed (`testbed.rs`).
//!
//! Layouts of the canonical ABI, beyond the viewer bed's:
//!
//! - `result<archive-info, failure>` (`open`) holds its payload at `RET + 8`, since
//!   `archive-info` starts with an `option<u64>`: the tag of `entries` at +0, its value at +8,
//!   `sequential` at +16, `encrypted` at +17.
//! - An `archive-entry` is [`ENTRY_BYTES`] (80) bytes: `folder` (ptr, len) at 0, `entry.name`
//!   (ptr, len) at 8, `entry.kind` at 16, `entry.size` (tag at 24, value at 32),
//!   `entry.modified` (tag at 40, ptr, len at 44), `entry.attributes` at 52, `packed` (tag at 56,
//!   value at 64), `encrypted` at 72.
//! - `entry-sinks.open` and `pack-sources.open` write a `result<u32, failure>` to the pointer
//!   they are handed: the tag at +0, the handle at +4.

use std::fmt::Write as _;

use super::{DATA, HEAP, READ_RET, REALLOC, RET, SCRATCH, component_of, ok_pair, ok_unit};
use crate::MAX_WINDOW_BYTES;

/// The size of one `archive-entry`.
pub const ENTRY_BYTES: u32 = 80;
/// Where `entry-sinks.open` and `pack-sources.open` write their result.
pub const HANDLE_RET: u32 = 12352;
/// The WIT enum index of `entry-kind`'s cases.
pub const FILE: u8 = 0;
pub const FOLDER: u8 = 1;
pub const LINK: u8 = 2;
/// The WIT enum index of `failure-kind`'s `bad-data` and `wrong-password`.
pub const BAD_DATA: u8 = 4;
pub const WRONG_PASSWORD: u8 = 5;

/// The exports of `interface packer`, with their core signatures.
#[derive(Clone, Copy, Debug)]
pub enum Export {
    Open,
    List,
    Extract,
    Pack,
    Delete,
}

impl Export {
    const ALL: [Self; 5] = [
        Self::Open,
        Self::List,
        Self::Extract,
        Self::Pack,
        Self::Delete,
    ];

    fn name(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::List => "list",
            Self::Extract => "extract",
            Self::Pack => "pack",
            Self::Delete => "delete",
        }
    }

    /// The flattened parameters of the canonical ABI.
    fn params(self) -> &'static str {
        match self {
            // archive, password (tag, ptr, len)
            Self::Open => "(param i32 i32 i32 i32)",
            Self::List => "",
            // indices (ptr, len)
            Self::Extract => "(param i32 i32)",
            // target, base (tag, handle), entries (ptr, len), level, password (tag, ptr, len)
            Self::Pack => "(param i32 i32 i32 i32 i32 i32 i32 i32 i32)",
            // base, target, indices (ptr, len)
            Self::Delete => "(param i32 i32 i32 i32)",
        }
    }
}

/// One entry of a bed's listing.
#[derive(Clone, Copy, Debug)]
pub struct BedEntry<'a> {
    pub folder: &'a str,
    pub name: &'a str,
    pub kind: u8,
    pub size: Option<u64>,
    pub packed: Option<u64>,
    pub encrypted: bool,
}

impl<'a> BedEntry<'a> {
    /// A file `name` in `folder` stating `size` bytes.
    #[must_use]
    pub fn file(folder: &'a str, name: &'a str, size: u64) -> Self {
        Self {
            folder,
            name,
            kind: FILE,
            size: Some(size),
            packed: None,
            encrypted: false,
        }
    }
}

/// One packer component, built from a body per export.
pub struct PackerBed {
    data: Vec<(u32, Vec<u8>)>,
    next: u32,
    bodies: Vec<String>,
    version: &'static str,
}

impl Default for PackerBed {
    fn default() -> Self {
        Self::new()
    }
}

impl PackerBed {
    /// A packer that works on an empty archive: `open` announces nothing, `list` ends at once,
    /// `extract`, `pack` and `delete` answer success without moving a byte.
    pub fn new() -> Self {
        Self {
            data: Vec::new(),
            next: DATA,
            bodies: Export::ALL
                .iter()
                .map(|export| match export {
                    Export::Open => ok_info(None, false, false),
                    Export::List | Export::Extract => ok_pair((0, 0)),
                    Export::Pack | Export::Delete => ok_unit(),
                })
                .collect(),
            version: rc_plugin_api::API_VERSION,
        }
    }

    /// Places `bytes` in a data segment; answers its pointer and length.
    pub fn data(&mut self, bytes: &[u8]) -> (u32, u32) {
        let at = self.next;
        let length = u32::try_from(bytes.len()).expect("small data");
        self.next = (at + length + 7) & !7;
        assert!(self.next <= HEAP, "test bed data overlaps the heap");
        self.data.push((at, bytes.to_vec()));
        (at, length)
    }

    /// Replaces the body of `export`; it leaves the result's pointer.
    pub fn body(mut self, export: Export, body: impl Into<String>) -> Self {
        self.bodies[export as usize] = body.into();
        self
    }

    /// `list` answering `entries` in one batch and then the end, and `extract` writing `content`
    /// into every entry asked for and finishing it.
    #[must_use]
    pub fn archive(mut self, entries: &[BedEntry<'_>], content: &[u8]) -> Self {
        let listed = self.entries(entries);
        let content = self.data(content);
        self.bodies[Export::List as usize] = list_once(listed);
        self.bodies[Export::Extract as usize] =
            extract_each(&format!("{}\n{FINISH}", write_entry(0, content)));
        self
    }

    /// Places `entries` as a `list<archive-entry>`; answers its pointer and count.
    pub fn entries(&mut self, entries: &[BedEntry<'_>]) -> (u32, u32) {
        let mut bytes = Vec::with_capacity(entries.len() * ENTRY_BYTES as usize);
        for entry in entries {
            let folder = self.data(entry.folder.as_bytes());
            let name = self.data(entry.name.as_bytes());
            bytes.extend_from_slice(&entry_bytes(folder, name, entry));
        }
        let (at, _) = self.data(&bytes);
        (at, u32::try_from(entries.len()).expect("few entries"))
    }

    /// Builds the component against contract `version`.
    pub fn contract(mut self, version: &'static str) -> Self {
        self.version = version;
        self
    }

    /// The core module as text.
    pub fn core_text(&self) -> String {
        let version = self.version;
        let mut text = format!(
            "(module\n\
             (import \"rcommander:plugin/host@{version}\" \"log\" (func $log (param i32 i32 i32 i32)))\n\
             (import \"rcommander:plugin/sink@{version}\" \"write-at\" (func $write_at (param i32 i64 i32 i32 i32)))\n\
             (import \"rcommander:plugin/source@{version}\" \"read-at\" (func $read_at (param i32 i64 i32 i32)))\n\
             (import \"rcommander:plugin/source@{version}\" \"should-stop\" (func $should_stop (result i32)))\n\
             (import \"rcommander:plugin/entry-sinks@{version}\" \"open\" (func $open_entry (param i64 i32)))\n\
             (import \"rcommander:plugin/entry-sinks@{version}\" \"finish\" (func $finish_entry (param i32 i32)))\n\
             (import \"rcommander:plugin/pack-sources@{version}\" \"open\" (func $open_source (param i32 i32)))\n\
             (import \"rcommander:plugin/pack-sources@{version}\" \"close\" (func $close_source (param i32)))\n\
             (memory (export \"memory\") 1)\n"
        );
        let _ = writeln!(text, "(global $heap (mut i32) (i32.const {HEAP}))");
        let _ = writeln!(text, "(global $listed (mut i32) (i32.const 0))");
        for (at, bytes) in &self.data {
            let escaped: String = bytes.iter().map(|byte| format!("\\{byte:02x}")).collect();
            let _ = writeln!(text, "(data (i32.const {at}) \"{escaped}\")");
        }
        text.push_str(REALLOC);
        for (export, body) in Export::ALL.iter().zip(&self.bodies) {
            let _ = writeln!(
                text,
                "(func (export \"rcommander:plugin/packer@{version}#{}\") {} (result i32) \
                 (local $i i32) (local $p i32) (local $s i32)\n{body})",
                export.name(),
                export.params()
            );
        }
        text.push_str(")\n");
        text
    }

    /// The component.
    pub fn build(&self) -> Vec<u8> {
        component_of(&self.core_text(), self.version, "packer-plugin")
    }
}

/// The bytes of one `archive-entry` with its strings at `folder` and `name`; no time, no
/// attribute.
fn entry_bytes(folder: (u32, u32), name: (u32, u32), entry: &BedEntry<'_>) -> [u8; 80] {
    let mut bytes = [0_u8; 80];
    bytes[0..4].copy_from_slice(&folder.0.to_le_bytes());
    bytes[4..8].copy_from_slice(&folder.1.to_le_bytes());
    bytes[8..12].copy_from_slice(&name.0.to_le_bytes());
    bytes[12..16].copy_from_slice(&name.1.to_le_bytes());
    bytes[16] = entry.kind;
    if let Some(size) = entry.size {
        bytes[24] = 1;
        bytes[32..40].copy_from_slice(&size.to_le_bytes());
    }
    if let Some(packed) = entry.packed {
        bytes[56] = 1;
        bytes[64..72].copy_from_slice(&packed.to_le_bytes());
    }
    bytes[72] = u8::from(entry.encrypted);
    bytes
}

/// `ok(archive-info)`.
pub fn ok_info(entries: Option<u64>, sequential: bool, encrypted: bool) -> String {
    let payload = RET + 8;
    let (tag, count) = entries.map_or((0, 0), |count| (1, count));
    format!(
        "(i32.store8 (i32.const {RET}) (i32.const 0))\n\
         (i32.store8 (i32.const {payload}) (i32.const {tag}))\n\
         (i64.store (i32.const {}) (i64.const {count}))\n\
         (i32.store8 (i32.const {}) (i32.const {}))\n\
         (i32.store8 (i32.const {}) (i32.const {}))\n\
         (i32.const {RET})",
        payload + 8,
        payload + 16,
        u8::from(sequential),
        payload + 17,
        u8::from(encrypted)
    )
}

/// `open` answering `err(failure { kind, code: some(code), params: [] })`: the payload of its
/// result lies at `RET + 8`, where the viewer bed's `err_failure` writes at `RET + 4`.
pub fn open_failure(kind: u8, (at, length): (u32, u32)) -> String {
    let payload = RET + 8;
    format!(
        "(i32.store8 (i32.const {RET}) (i32.const 1))\n\
         (i32.store8 (i32.const {payload}) (i32.const {kind}))\n\
         (i32.store8 (i32.const {}) (i32.const 1))\n\
         (i32.store (i32.const {}) (i32.const {at}))\n(i32.store (i32.const {}) (i32.const {length}))\n\
         (i32.store (i32.const {}) (i32.const 0))\n(i32.store (i32.const {}) (i32.const 0))\n\
         (i32.const {RET})",
        payload + 4,
        payload + 8,
        payload + 12,
        payload + 16,
        payload + 20
    )
}

/// `list` answering `entries` (ptr, count) the first time and the end after it.
pub fn list_once(entries: (u32, u32)) -> String {
    format!(
        "(if (result i32) (global.get $listed)\n\
           (then {})\n\
           (else (global.set $listed (i32.const 1)) {}))",
        ok_pair((0, 0)),
        ok_pair(entries)
    )
}

/// `list` answering `count` files named `name` without a size, every time it is asked: a
/// listing that never ends. The entries lie from 64 KiB on, in memory grown once.
pub fn list_forever(count: u32, name: (u32, u32)) -> String {
    let pages = (u64::from(count) * u64::from(ENTRY_BYTES)).div_ceil(65536) + 1;
    format!(
        "(if (i32.lt_u (memory.size) (i32.const {}))\n\
           (then (drop (memory.grow (i32.const {pages})))))\n\
         (local.set $p (i32.const 65536))\n\
         (local.set $i (i32.const 0))\n\
         (block $done (loop $next\n\
           (br_if $done (i32.ge_u (local.get $i) (i32.const {count})))\n\
           (i32.store (i32.add (local.get $p) (i32.const 8)) (i32.const {}))\n\
           (i32.store (i32.add (local.get $p) (i32.const 12)) (i32.const {}))\n\
           (local.set $p (i32.add (local.get $p) (i32.const {ENTRY_BYTES})))\n\
           (local.set $i (i32.add (local.get $i) (i32.const 1)))\n\
           (br $next)))\n{}",
        pages + 1,
        name.0,
        name.1,
        ok_pair((65536, count))
    )
}

/// `extract` running `inner` for every index it is asked for whose sink the host opened; the
/// sink's handle is the local `$s`, the index's position the local `$i`. Answers no failure.
pub fn extract_each(inner: &str) -> String {
    format!(
        "(local.set $i (i32.const 0))\n\
         (block $done (loop $next\n\
           (br_if $done (i32.ge_u (local.get $i) (local.get 1)))\n\
           {}\n\
           (if (i32.eqz (i32.load8_u (i32.const {HANDLE_RET}))) (then\n\
             (local.set $s (i32.load (i32.const {})))\n\
             {inner}))\n\
           (local.set $i (i32.add (local.get $i) (i32.const 1)))\n\
           (br $next)))\n{}",
        open_asked(0),
        HANDLE_RET + 4,
        ok_pair((0, 0))
    )
}

/// `entry-sinks.open` of the index at position `$i` of `extract`'s list plus `offset`: 0 asks
/// for what was asked, anything else for an entry the call does not hold.
pub fn open_asked(offset: u64) -> String {
    format!(
        "(call $open_entry (i64.add (i64.load (i32.add (local.get 0) \
         (i32.mul (local.get $i) (i32.const 8)))) (i64.const {offset})) (i32.const {HANDLE_RET}))"
    )
}

/// `sink.write-at($s, offset, bytes)`, its result ignored.
pub fn write_entry(offset: u64, (at, length): (u32, u32)) -> String {
    format!(
        "(call $write_at (local.get $s) (i64.const {offset}) (i32.const {at}) \
         (i32.const {length}) (i32.const {SCRATCH}))"
    )
}

/// `entry-sinks.finish($s)`, its result ignored.
pub const FINISH: &str = "(call $finish_entry (local.get $s) (i32.const 8192))";

/// `pack` copying the first window of the file at position 0 into the target, then closing it.
pub fn pack_first() -> String {
    format!(
        "(call $open_source (i32.const 0) (i32.const {HANDLE_RET}))\n\
         (local.set $s (i32.load (i32.const {})))\n\
         (call $read_at (local.get $s) (i64.const 0) (i32.const {MAX_WINDOW_BYTES}) \
         (i32.const {READ_RET}))\n\
         (call $write_at (local.get 0) (i64.const 0) (i32.load (i32.const {})) \
         (i32.load (i32.const {})) (i32.const {SCRATCH}))\n\
         (call $close_source (local.get $s))\n{}",
        HANDLE_RET + 4,
        READ_RET + 4,
        READ_RET + 8,
        ok_unit()
    )
}

/// `delete` copying the first window of the base archive into the target.
pub fn delete_copying() -> String {
    format!(
        "(call $read_at (local.get 0) (i64.const 0) (i32.const {MAX_WINDOW_BYTES}) \
         (i32.const {READ_RET}))\n\
         (call $write_at (local.get 1) (i64.const 0) (i32.load (i32.const {})) \
         (i32.load (i32.const {})) (i32.const {SCRATCH}))\n{}",
        READ_RET + 4,
        READ_RET + 8,
        ok_unit()
    )
}
