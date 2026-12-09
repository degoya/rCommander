//! The viewer world's shapes, mirrored one to one from `docs/plugins.md` ("The worlds"), so the
//! guest binding (`src/guest.rs`) maps each to its WIT twin without logic of its own. `purpose`
//! and `theme` are not mirrored: the Python viewer answers the same for the Lister and Quick
//! View and names token classes, never colours.
//!
//! The shapes every bundled viewer shares are `rc-plugin-kit`'s (RC-120-29), re-exported here. A
//! Python script uses every class but `key`: `literal` for `True False None`, `type-name` for
//! classes and built-in types, `function` for decorators, built-in functions and defined names,
//! `invalid` for a string left open.

pub use rc_plugin_kit::types::{
    Document, Failure, FailureKind, Output, Sink, Source, Token, TokenClass, TreeNode,
};
