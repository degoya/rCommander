//! The viewer world's shapes, mirrored one to one from `docs/plugins.md` ("The worlds"), so the
//! guest binding (`src/guest.rs`) maps each to its WIT twin without logic of its own. `purpose`,
//! `theme` and the tokens are not mirrored: the Office viewer answers the same for the Lister and
//! Quick View and offers neither `highlighted` nor a picture.
//!
//! The shapes every bundled viewer shares are `rc-plugin-kit`'s (RC-120-29), re-exported here.

pub use rc_plugin_kit::types::{Document, Failure, FailureKind, Output, Sink, Source, TreeNode};
