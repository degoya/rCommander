//! The test bed of the file-system world (RC-120-41): trees that list, read and write, and ones
//! that never end, write too much, ask too often or answer nonsense - written as WebAssembly text
//! like the viewer's bed (`testbed.rs`).
//!
//! Layouts of the canonical ABI, beyond the viewer bed's:
//!
//! - An `entry` is [`ENTRY_BYTES`] (48) bytes: `name` (ptr, len) at 0, `kind` at 8, `size` (tag at
//!   16, value at 24), `modified` (tag at 32, ptr, len at 36), `attributes` at 44.
//! - `result<listing, failure>` (`list`) holds its payload at `RET + 4`: `entries` (ptr, len) at
//!   +0, `next` (tag at +8, ptr, len at +12).
//! - `result<entry, failure>` (`stat`) holds it at `RET + 8`, since an entry has an `option<u64>`.
//! - `option<u64>` (`free-space`) has its tag at +0 and its value at +8.
//! - A `prompt` is `code` (ptr, len) and `params` (ptr, len), 16 bytes.

use std::fmt::Write as _;

use super::{
    DATA, HEAP, READ_RET, REALLOC, RET, SCRATCH, component_of, err_failure, ok_unit,
    packer::open_failure,
};
use crate::MAX_WINDOW_BYTES;

/// The size of one `entry`.
pub const ENTRY_BYTES: u32 = 48;
/// Where `ask.choice` and `ask.text` write their result.
pub const ASK_RET: u32 = 12384;
/// The WIT enum index of `entry-kind`'s cases.
pub const FILE: u8 = 0;
pub const FOLDER: u8 = 1;
/// The WIT enum index of `failure-kind`'s `not-found`.
pub const NOT_FOUND: u8 = 0;

/// The exports of `interface filesystem`, with their core signatures.
#[derive(Clone, Copy, Debug)]
pub enum Export {
    List,
    Stat,
    Read,
    Write,
    Rename,
    Mkdir,
    RemoveFile,
    RemoveDir,
    SetMtime,
    SetAttributes,
    FreeSpace,
}

impl Export {
    const ALL: [Self; 11] = [
        Self::List,
        Self::Stat,
        Self::Read,
        Self::Write,
        Self::Rename,
        Self::Mkdir,
        Self::RemoveFile,
        Self::RemoveDir,
        Self::SetMtime,
        Self::SetAttributes,
        Self::FreeSpace,
    ];

    fn name(self) -> &'static str {
        match self {
            Self::List => "list",
            Self::Stat => "stat",
            Self::Read => "read",
            Self::Write => "write",
            Self::Rename => "rename",
            Self::Mkdir => "mkdir",
            Self::RemoveFile => "remove-file",
            Self::RemoveDir => "remove-dir",
            Self::SetMtime => "set-mtime",
            Self::SetAttributes => "set-attributes",
            Self::FreeSpace => "free-space",
        }
    }

    /// The flattened parameters of the canonical ABI; every one starts with the path (ptr, len).
    fn params(self) -> &'static str {
        match self {
            // cursor (tag, ptr, len)
            Self::List => "(param i32 i32 i32 i32 i32)",
            Self::Stat | Self::Mkdir | Self::RemoveFile | Self::RemoveDir | Self::FreeSpace => {
                "(param i32 i32)"
            }
            // offset, length (tag, value), out
            Self::Read => "(param i32 i32 i64 i32 i64 i32)",
            // mode, src; the modified time (ptr, len)
            Self::Write | Self::SetMtime => "(param i32 i32 i32 i32)",
            // new path (ptr, len), replace
            Self::Rename => "(param i32 i32 i32 i32 i32)",
            Self::SetAttributes => "(param i32 i32 i32)",
        }
    }
}

/// One entry of a bed's answers.
#[derive(Clone, Copy, Debug)]
pub struct BedEntry<'a> {
    pub name: &'a str,
    pub kind: u8,
    pub size: Option<u64>,
    pub modified: Option<&'a str>,
    pub attributes: u32,
}

impl<'a> BedEntry<'a> {
    /// A file `name` of `size` bytes, without a time or an attribute.
    #[must_use]
    pub fn file(name: &'a str, size: u64) -> Self {
        Self {
            name,
            kind: FILE,
            size: Some(size),
            modified: None,
            attributes: 0,
        }
    }

    /// A folder `name`.
    #[must_use]
    pub fn folder(name: &'a str) -> Self {
        Self {
            name,
            kind: FOLDER,
            size: None,
            modified: None,
            attributes: 0,
        }
    }
}

/// One file system component, built from a body per export.
pub struct FilesystemBed {
    data: Vec<(u32, Vec<u8>)>,
    next: u32,
    bodies: Vec<String>,
    version: &'static str,
    world: &'static str,
}

impl Default for FilesystemBed {
    fn default() -> Self {
        Self::new()
    }
}

impl FilesystemBed {
    /// A tree that works: an empty root, every other path `not-found`; the changes answer success
    /// without doing anything, the free space is not known.
    pub fn new() -> Self {
        let mut bed = Self {
            data: Vec::new(),
            next: DATA,
            bodies: Vec::new(),
            version: rc_plugin_api::API_VERSION,
            world: "filesystem-plugin",
        };
        let code = bed.data(b"tst.missing");
        let root = bed.entry(&BedEntry::folder("/"));
        bed.bodies = Export::ALL
            .iter()
            .map(|export| match export {
                Export::List => at_root(&ok_listing((0, 0), None), &err_failure(NOT_FOUND, code)),
                Export::Stat => at_root(&root, &open_failure(NOT_FOUND, code)),
                Export::FreeSpace => free(None),
                _ => ok_unit(),
            })
            .collect();
        bed
    }

    /// The same tree as a connection (RC-130-09): `$field`, `$request`, `$send` and `$receive` are
    /// there for the bodies (`connection.rs`).
    pub fn connection() -> Self {
        Self {
            world: super::connection::WORLD,
            ..Self::new()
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
    #[must_use]
    pub fn body(mut self, export: Export, body: impl Into<String>) -> Self {
        self.bodies[export as usize] = body.into();
        self
    }

    /// Places `entries` as a `list<entry>`; answers its pointer and count.
    pub fn entries(&mut self, entries: &[BedEntry<'_>]) -> (u32, u32) {
        let mut bytes = Vec::with_capacity(entries.len() * ENTRY_BYTES as usize);
        for entry in entries {
            bytes.extend_from_slice(&self.entry_bytes(entry));
        }
        let (at, _) = self.data(&bytes);
        (at, u32::try_from(entries.len()).expect("few entries"))
    }

    /// `stat` answering `ok(entry)`: the whole result laid out as data.
    pub fn entry(&mut self, entry: &BedEntry<'_>) -> String {
        let mut bytes = vec![0_u8; 8];
        bytes.extend_from_slice(&self.entry_bytes(entry));
        let (at, _) = self.data(&bytes);
        format!("(i32.const {at})")
    }

    fn entry_bytes(&mut self, entry: &BedEntry<'_>) -> [u8; ENTRY_BYTES as usize] {
        let name = self.data(entry.name.as_bytes());
        let mut bytes = [0_u8; ENTRY_BYTES as usize];
        bytes[0..4].copy_from_slice(&name.0.to_le_bytes());
        bytes[4..8].copy_from_slice(&name.1.to_le_bytes());
        bytes[8] = entry.kind;
        if let Some(size) = entry.size {
            bytes[16] = 1;
            bytes[24..32].copy_from_slice(&size.to_le_bytes());
        }
        if let Some(modified) = entry.modified {
            let modified = self.data(modified.as_bytes());
            bytes[32] = 1;
            bytes[36..40].copy_from_slice(&modified.0.to_le_bytes());
            bytes[40..44].copy_from_slice(&modified.1.to_le_bytes());
        }
        bytes[44..48].copy_from_slice(&entry.attributes.to_le_bytes());
        bytes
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
             (import \"rcommander:plugin/ask@{version}\" \"confirm\" (func $confirm (param i32 i32 i32 i32) (result i32)))\n\
             (import \"rcommander:plugin/ask@{version}\" \"choice\" (func $choice (param i32 i32 i32 i32 i32 i32 i32)))\n\
             (import \"rcommander:plugin/ask@{version}\" \"text\" (func $text (param i32 i32 i32 i32 i32 i32 i32 i32)))\n\
"
        );
        if self.world == super::connection::WORLD {
            text.push_str(&super::connection::imports(version));
        }
        text.push_str("(memory (export \"memory\") 1)\n");
        let _ = writeln!(text, "(global $heap (mut i32) (i32.const {HEAP}))");
        for (at, bytes) in &self.data {
            let escaped: String = bytes.iter().map(|byte| format!("\\{byte:02x}")).collect();
            let _ = writeln!(text, "(data (i32.const {at}) \"{escaped}\")");
        }
        text.push_str(REALLOC);
        for (export, body) in Export::ALL.iter().zip(&self.bodies) {
            let _ = writeln!(
                text,
                "(func (export \"rcommander:plugin/filesystem@{version}#{}\") {} (result i32) \
                 (local $i i32) (local $p i32)\n{body})",
                export.name(),
                export.params()
            );
        }
        text.push_str(")\n");
        text
    }

    /// The component.
    pub fn build(&self) -> Vec<u8> {
        component_of(&self.core_text(), self.version, self.world)
    }
}

/// `root` for a path of one byte, `other` for any other.
pub fn at_root(root: &str, other: &str) -> String {
    format!("(if (result i32) (i32.eq (local.get 1) (i32.const 1))\n(then {root})\n(else {other}))")
}

/// `ok(listing)` of `entries` (ptr, count) with the cursor `next` (ptr, len).
pub fn ok_listing(entries: (u32, u32), next: Option<(u32, u32)>) -> String {
    let payload = RET + 4;
    let (tag, cursor) = next.map_or((0, (0, 0)), |next| (1, next));
    format!(
        "(i32.store8 (i32.const {RET}) (i32.const 0))\n\
         (i32.store (i32.const {payload}) (i32.const {}))\n(i32.store (i32.const {}) (i32.const {}))\n\
         (i32.store8 (i32.const {}) (i32.const {tag}))\n\
         (i32.store (i32.const {}) (i32.const {}))\n(i32.store (i32.const {}) (i32.const {}))\n\
         (i32.const {RET})",
        entries.0,
        payload + 4,
        entries.1,
        payload + 8,
        payload + 12,
        cursor.0,
        payload + 16,
        cursor.1
    )
}

/// `list` answering `count` files without a name or a size: zeroed memory, grown behind the first
/// page.
pub fn many_entries(count: u32) -> String {
    let pages = (u64::from(count) * u64::from(ENTRY_BYTES)).div_ceil(65536) + 1;
    format!(
        "(drop (memory.grow (i32.const {pages})))\n{}",
        ok_listing((65536, count), None)
    )
}

/// `free-space` answering `bytes`.
pub fn free(bytes: Option<u64>) -> String {
    let (tag, value) = bytes.map_or((0, 0), |bytes| (1, bytes));
    format!(
        "(i32.store8 (i32.const {RET}) (i32.const {tag}))\n\
         (i64.store (i32.const {}) (i64.const {value}))\n(i32.const {RET})",
        RET + 8
    )
}

/// `sink.write-at(out, offset, bytes)` in `read`, its result ignored.
pub fn write_out(offset: u64, (at, length): (u32, u32)) -> String {
    super::write(5, offset, (at, length))
}

/// One write of a window and a byte, from memory grown for it.
pub fn write_more_than_a_window() -> String {
    format!(
        "(drop (memory.grow (i32.const 17)))\n{}",
        write_out(0, (0, MAX_WINDOW_BYTES + 1))
    )
}

/// `write` reading the first window of its source and logging it at the level `level`.
pub fn log_source(level: (u32, u32)) -> String {
    format!(
        "(call $read_at (local.get 3) (i64.const 0) (i32.const {MAX_WINDOW_BYTES}) \
         (i32.const {READ_RET}))\n\
         (call $log (i32.const {}) (i32.const {}) (i32.load (i32.const {})) \
         (i32.load (i32.const {})))\n{}",
        level.0,
        level.1,
        READ_RET + 4,
        READ_RET + 8,
        ok_unit()
    )
}

/// `write` that reads behind the end of its source for ever: windows without a byte.
pub fn read_nothing_forever() -> String {
    format!(
        "(loop $again (call $read_at (local.get 3) (i64.const 1000000) (i32.const 1) \
         (i32.const {READ_RET})) (br $again)) unreachable"
    )
}

/// `read` writing no byte for ever.
pub fn write_nothing_forever() -> String {
    format!(
        "(loop $again (call $write_at (local.get 5) (i64.const 0) (i32.const 0) (i32.const 0) \
         (i32.const {SCRATCH})) (br $again)) unreachable"
    )
}

/// `ask.confirm(code)` put `times` times (for ever when `None`); a trap when the answer is another
/// than `expected` for one of them, if that is given.
pub fn confirm((at, length): (u32, u32), times: Option<u32>, expected: Option<bool>) -> String {
    let asked = format!(
        "(call $confirm (i32.const {at}) (i32.const {length}) (i32.const 0) (i32.const 0))"
    );
    let checked = match expected {
        Some(expected) => format!(
            "(if (i32.ne {asked} (i32.const {})) (then unreachable))",
            u8::from(expected)
        ),
        None => format!("(drop {asked})"),
    };
    let Some(times) = times else {
        return format!("(loop $again {checked} (br $again)) unreachable");
    };
    format!(
        "(local.set $i (i32.const 0))\n\
         (block $done (loop $next\n\
           (br_if $done (i32.ge_u (local.get $i) (i32.const {times})))\n\
           {checked}\n\
           (local.set $i (i32.add (local.get $i) (i32.const 1)))\n\
           (br $next)))\n{}",
        ok_unit()
    )
}

/// `ask.choice(code, options)` over `count` options that are each `code`; a trap when the answer
/// is another than `expected`. `options` is where [`FilesystemBed::prompts`] placed them.
pub fn choose(code: (u32, u32), options: (u32, u32), expected: Option<u32>) -> String {
    let check = match expected {
        Some(index) => format!(
            "(if (i32.or (i32.eqz (i32.load8_u (i32.const {ASK_RET}))) \
             (i32.ne (i32.load (i32.const {})) (i32.const {index}))) (then unreachable))",
            ASK_RET + 4
        ),
        None => format!("(if (i32.load8_u (i32.const {ASK_RET})) (then unreachable))"),
    };
    format!(
        "(call $choice (i32.const {}) (i32.const {}) (i32.const 0) (i32.const 0) \
         (i32.const {}) (i32.const {}) (i32.const {ASK_RET}))\n{check}\n{}",
        code.0,
        code.1,
        options.0,
        options.1,
        ok_unit()
    )
}

/// `ask.text(code, params, default)`; a trap when the answer has another length than `expected`.
pub fn type_text(
    code: (u32, u32),
    params: (u32, u32),
    default: (u32, u32),
    expected: Option<u32>,
) -> String {
    let check = match expected {
        Some(length) => format!(
            "(if (i32.or (i32.eqz (i32.load8_u (i32.const {ASK_RET}))) \
             (i32.ne (i32.load (i32.const {})) (i32.const {length}))) (then unreachable))",
            ASK_RET + 8
        ),
        None => format!("(if (i32.load8_u (i32.const {ASK_RET})) (then unreachable))"),
    };
    format!(
        "(call $text (i32.const {}) (i32.const {}) (i32.const {}) (i32.const {}) (i32.const 1) \
         (i32.const {}) (i32.const {}) (i32.const {ASK_RET}))\n{check}\n{}",
        code.0,
        code.1,
        params.0,
        params.1,
        default.0,
        default.1,
        ok_unit()
    )
}

impl FilesystemBed {
    /// Places `count` prompts, each `code` without a placeholder; answers pointer and count.
    pub fn prompts(&mut self, code: (u32, u32), count: u32) -> (u32, u32) {
        let mut bytes = Vec::new();
        for _ in 0..count {
            for word in [code.0, code.1, 0, 0] {
                bytes.extend_from_slice(&word.to_le_bytes());
            }
        }
        (self.data(&bytes).0, count)
    }

    /// Places one placeholder `key` = `value`; answers pointer and count.
    pub fn placeholder(&mut self, key: &str, value: &str) -> (u32, u32) {
        let (key, value) = (self.data(key.as_bytes()), self.data(value.as_bytes()));
        let bytes = super::list_bytes(&[key, value]);
        (self.data(&bytes).0, 1)
    }
}
