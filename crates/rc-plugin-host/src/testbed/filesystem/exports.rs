//! What a tree's component exports, and what the bodies about the version of a file answer.

use super::{super::write, RET};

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
    StatVersion,
    ReadVersion,
    WriteVersion,
    RenameVersion,
    RemoveVersion,
}

impl Export {
    pub(super) const ALL: [Self; 16] = [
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
        Self::StatVersion,
        Self::ReadVersion,
        Self::WriteVersion,
        Self::RenameVersion,
        Self::RemoveVersion,
    ];

    pub(super) fn name(self) -> &'static str {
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
            Self::StatVersion => "stat-version",
            Self::ReadVersion => "read-version",
            Self::WriteVersion => "write-version",
            Self::RenameVersion => "rename-version",
            Self::RemoveVersion => "remove-version",
        }
    }

    /// The flattened parameters of the canonical ABI; every one starts with the path (ptr, len).
    pub(super) fn params(self) -> &'static str {
        match self {
            // cursor (tag, ptr, len)
            Self::List => "(param i32 i32 i32 i32 i32)",
            Self::Stat
            | Self::Mkdir
            | Self::RemoveFile
            | Self::RemoveDir
            | Self::FreeSpace
            | Self::StatVersion => "(param i32 i32)",
            // offset, length (tag, value), out
            Self::Read => "(param i32 i32 i64 i32 i64 i32)",
            // the version (ptr, len), then offset, length, out
            Self::ReadVersion => "(param i32 i32 i32 i32 i64 i64 i32)",
            // the version, src
            Self::WriteVersion => "(param i32 i32 i32 i32 i32)",
            // new path, the version
            Self::RenameVersion => "(param i32 i32 i32 i32 i32 i32)",
            // mode, src; the modified time (ptr, len); the version (ptr, len)
            Self::Write | Self::SetMtime | Self::RemoveVersion => "(param i32 i32 i32 i32)",
            // new path (ptr, len), replace
            Self::Rename => "(param i32 i32 i32 i32 i32)",
            Self::SetAttributes => "(param i32 i32 i32)",
        }
    }
    /// Whether a component of contract `version` exports it (RC-130-13).
    pub(super) fn in_contract(self, version: &str) -> bool {
        version != "0.9.0" || (self as usize) < Self::StatVersion as usize
    }
}

/// `stat-version` answering `some(version)`.
pub fn ok_version((at, length): (u32, u32)) -> String {
    let payload = RET + 4;
    format!(
        "(i32.store8 (i32.const {RET}) (i32.const 0))\n(i32.store8 (i32.const {payload}) (i32.const 1))\n\
         (i32.store (i32.const {}) (i32.const {at}))\n(i32.store (i32.const {}) (i32.const {length}))\n\
         (i32.const {RET})",
        payload + 4,
        payload + 8
    )
}

/// [`super::write_out`] in `read-version`.
pub fn write_out_version(offset: u64, bytes: (u32, u32)) -> String {
    write(6, offset, bytes)
}
