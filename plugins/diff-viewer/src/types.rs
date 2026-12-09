//! The viewer world's shapes, mirrored one to one from `docs/plugins.md` ("The worlds"), so the
//! guest binding (`src/guest.rs`) maps each to its WIT twin without logic of its own. `purpose`
//! and `theme` are not mirrored: the diff viewer answers the same for the Lister and Quick View
//! and names token classes, never colours.
//!
//! The shapes every bundled viewer shares are `rc-plugin-kit`'s (RC-120-29), re-exported here.
//! [`Source`] stays this viewer's own: its `name` lends the name instead of copying it. A diff
//! uses `number` (added), `invalid` (removed), `keyword`, `function`, `type-name` and `comment`.

pub use rc_plugin_kit::types::{
    Document, Failure, FailureKind, Output, Sink, Token, TokenClass, TreeNode,
};

/// The `source` interface over one handle: the file being viewed, read in windows.
pub trait Source {
    /// `info(src).size`.
    fn size(&self) -> u64;
    /// `info(src).name`: the file's name, which tells `probe` how the file was offered.
    fn name(&self) -> &str;
    /// `read-at`: at most `length` bytes (at most 1 MiB) from `offset`; fewer only at the end.
    fn read_at(&mut self, offset: u64, length: u32) -> Result<Vec<u8>, Failure>;
    /// `should-stop`: the person moved on; the running call ends with `cancelled`.
    fn should_stop(&mut self) -> bool {
        false
    }
    /// `progress`.
    fn progress(&mut self, _done: u64, _total: Option<u64>) {}
}
