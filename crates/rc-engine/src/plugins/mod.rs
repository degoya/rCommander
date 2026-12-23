//! Viewer plugins in Lister and Quick View (RC-100-13, stage 1 of `docs/plugins.md`): the
//! adapter between the plugin runtime (`rc-plugin-host`, RC-100-08) and the window's document
//! model (RC-100-10).
//!
//! - `set.rs` - [`ViewerPlugins`]: the installed, enabled viewers and which claim a file, in the
//!   order they are asked, without running any; `load.rs` - loading them (`rc_plugin_host::installed`, RC-100-09).
//! - `open.rs` - [`ViewerPlugins::open`]: the sensitive-file check, `probe` of each claim in
//!   turn, `open`, the first output into a session file, cancellation; [`Opening`] says what the
//!   window shows. `write.rs` - writing the text or the picture into a file of its own.
//! - `document.rs` - [`PluginDocument`]: the output files, the views, and the session behind the
//!   token spans, the tree and the output written on the first switch to it (RC-100-29).
//! - `streams.rs` - the file as the plugin's source on any backend, the output sink and the line
//!   starts counted while it is written; `settings.rs` - the `plugins.*` settings it follows.
//! - `packer.rs` - packer plugins behind the archive backend (RC-120-40): which one opens a
//!   file (`packer/choice.rs`), and the archive its plugin opened, for `rc_vfs::ArchiveFs`.
//! - `content.rs` - content plugins behind the column sets' plugin fields (RC-120-42): what they
//!   offer and their values, for `columns/content.rs`.
//! - `filesystem/` - file-system plugins as backends (RC-120-41): their trees in panels, jobs and
//!   MCP as a server's files are; `words.rs` - what a plugin says of its failure.
//! - `ask.rs` - the questions a file-system or connection plugin puts to the person (RC-120-41):
//!   its texts, one question of a plugin at a time, the window's answer (`plugins.answer`).
//!
//! No tool of MCP runs through here: it reads files with its own tools, which never run a plugin,
//! and only the window answers a question.

mod ask;
mod codes;
mod content;
mod document;
mod filesystem;
mod load;
mod open;
mod packer;
mod set;
mod settings;
mod streams;
pub(crate) mod words;
mod write;

#[cfg(test)]
pub(crate) mod test_support;

pub(crate) use ask::PluginAskDesk;
pub use ask::{
    MAX_PLUGIN_ANSWER_CHARS, MAX_PLUGIN_QUESTIONS, PluginAnswer, PluginQuestion, PluginQuestionKind,
};
pub use codes::{
    ALL_CODES, PLUGIN_CONNECTION_NEEDED, PLUGIN_DISABLED, PLUGIN_FAILED, PLUGIN_FILE_CHANGED,
    PLUGIN_KEY_CHANGED, PLUGIN_LISTING_TOO_LARGE, PLUGIN_MISSING, PLUGIN_NOT_APPROVED,
    PLUGIN_TREE_MISSING, failure_code,
};
pub(crate) use content::ContentPlugins;
pub use document::{PictureFormat, PluginDocument};
pub use filesystem::PluginTree;
#[cfg(any(test, feature = "test-support"))]
pub use filesystem::test_support as tree_testing;
pub(crate) use filesystem::{TreeDesk, same_scheme, tree_drive_id};
pub use open::{OpenRequest, Opening};
pub(crate) use packer::{PackerChoice, PackerDesk};
pub use rc_plugin_api::viewer::{Output, Purpose, Theme, Token, TokenClass, TreeNode};
pub use rc_plugin_host::codes::{
    PLUGIN_CANCELLED, PLUGIN_OUTPUT_NOT_OFFERED, PLUGIN_SECRET_MISSING,
};
pub use set::{InstalledViewer, MAX_CANDIDATES, MAX_HEAD_BYTES, ViewerPlugins};
pub use settings::PluginSettings;
pub(crate) use settings::stored_plugin_settings;
