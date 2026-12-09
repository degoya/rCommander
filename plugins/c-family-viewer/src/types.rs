//! The viewer world's shapes, mirrored one to one from `docs/plugins.md` ("The worlds"), so the
//! guest binding (`src/guest.rs`) maps each to its WIT twin without logic of its own. `purpose`
//! and `theme` are not mirrored: the C-family viewer answers the same for the Lister and Quick
//! View and names token classes, never colours.
//!
//! The shapes every bundled viewer shares are `rc-plugin-kit`'s (RC-120-29), re-exported here. The
//! C family uses every class but `key`: `literal` for `true false null`, `type-name` for built-in
//! types, declared types and Rust lifetimes, `function` for calls, defined functions, macros,
//! annotations and attributes, `invalid` for a string left open.

pub use rc_plugin_kit::types::{
    Document, Failure, FailureKind, Output, Sink, Source, Token, TokenClass, TreeNode,
};
