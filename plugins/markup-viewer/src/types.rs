//! The viewer world's shapes, mirrored one to one from `docs/plugins.md` ("The worlds"), so the
//! guest binding (`src/guest.rs`) maps each to its WIT twin without logic of its own. `purpose`
//! and `theme` are not mirrored: the markup viewer answers the same for the Lister and Quick
//! View and names token classes, never colours.
//!
//! The shapes every bundled viewer shares are `rc-plugin-kit`'s (RC-120-29), re-exported here. The
//! markup formats name a class by role, not by code (`README.md` of the plugin has the table):
//! `keyword` for titles, commands and entry types, `key` for fields, labels and targets, `string`
//! for literal text and values, `comment`, `function` for roles and defined commands, `type-name`
//! for environments, links and citation keys, `literal` for emphasis, `number`, `operator` and
//! `punctuation`.

pub use rc_plugin_kit::types::{
    Document, Failure, FailureKind, Output, Sink, Source, Token, TokenClass, TreeNode,
};
