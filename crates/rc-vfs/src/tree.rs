//! What a plugin's tree of files says about itself beyond [`crate::Capabilities`] (RC-120-41).

/// The changes a plugin's tree takes, from its manifest's `[filesystem] features`: asked before a
/// call, so nothing a tree does not name is ever called for, and by `rc-ops` for how a file is
/// written there - through a part file, continued or in one go.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "one flag per feature of the manifest, each asked on its own"
)]
pub struct TreeFeatures {
    /// Files are written.
    pub write: bool,
    /// A file is continued at its end: an upload cut short goes on.
    pub append: bool,
    /// Files are renamed and moved.
    pub rename: bool,
    /// Folders are renamed and moved with everything in them.
    pub rename_folders: bool,
    pub mkdir: bool,
    pub delete: bool,
    pub set_attributes: bool,
    /// A file written appears whole or not at all, so it needs no part file.
    pub whole_writes: bool,
}

impl TreeFeatures {
    /// Whether a file goes there under a part name, renamed once it is complete.
    #[must_use]
    pub const fn takes_parts(&self) -> bool {
        self.rename && !self.whole_writes
    }

    /// Whether a part file there is continued: an upload cut short keeps it.
    #[must_use]
    pub const fn continues_parts(&self) -> bool {
        self.takes_parts() && self.append
    }
}
