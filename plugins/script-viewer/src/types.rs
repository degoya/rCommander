//! The viewer world's shapes, mirrored one to one from `docs/plugins.md` ("The worlds"), so the
//! guest binding (`src/guest.rs`) maps each to its WIT twin without logic of its own. `purpose`
//! and `theme` are not mirrored: the script viewer answers the same for the Lister and Quick
//! View and names token classes, never colours.
//!
//! The shapes every bundled viewer shares are `rc-plugin-kit`'s (RC-120-29), re-exported here. The
//! scripts use every class: `key` for variables (`@name`, `$name`, `%name`), hash keys and labels,
//! `literal` for `nil`, `true`, `undef`, `Nothing` and Ruby's symbols, `type-name` for constants,
//! classes and modules, `function` for called, defined and well-known functions, `invalid` for a
//! string left open.

pub use rc_plugin_kit::types::{
    Document, Failure, FailureKind, Output, Sink, Source, Token, TokenClass, TreeNode,
};
