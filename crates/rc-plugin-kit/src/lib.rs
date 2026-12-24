//! The scaffold rCommander's bundled plugins share (RC-120-29), so a fix in the reader or the
//! line index is made once instead of in every plugin that carried a copy.
//!
//! - [`types`]: the viewer world's shapes, mirrored one to one from the contract
//!   (`crates/rc-plugin-api/wit/rcommander.wit`), so a plugin's logic is plain Rust that `cargo
//!   test` runs natively and its `src/guest.rs` maps each to its WIT twin.
//! - [`reader`]: a buffered reader over a [`types::Source`], windows through `read-at`, lines split
//!   by the file's code unit.
//! - [`lines`]: the line index, a checkpoint every so many lines or bytes, generic over the state
//!   a plugin's lexer keeps at a line start.
//! - [`utf8`]: the text a viewer writes is UTF-8; a line's token spans moved onto that text.
//! - [`lookahead`]: the reader of a lexer that walks bytes rather than lines: `peek`, `look`,
//!   `seek` over the same windows.
//! - [`lossy`]: the text beside it, what one character takes in the source and in the text, and
//!   the text written in windows.
//! - [`tokens`]: the tokens of the lines asked for, for a lexer that takes a line at a time and
//!   remembers the strings left open.
//! - [`viewer_guest!`]: the WIT side of a viewer, written into the module where the plugin's
//!   `wit_bindgen::generate!` wrote its bindings: the handle, the sink, the open document and the
//!   conversions to and from the WIT twins of [`types`].
//! - `test_support` (feature `test-support`, a plugin's dev-dependency): a source in memory or
//!   generated on the fly that counts its reads, and a sink in memory.
//!
//! The crate builds for `wasm32-unknown-unknown`: a plugin takes `rc-plugin-kit.workspace = true`.
//! The SDK's templates (`sdk/templates/`) keep their own copy of the types, so a plugin outside
//! this repository builds without the crate; `scripts/check-sdk-templates.sh` holds the two
//! together.

mod guest;
pub mod lines;
pub mod lookahead;
pub mod lossy;
pub mod reader;
pub mod tokens;
pub mod types;
pub mod utf8;

#[cfg(any(test, feature = "test-support"))]
pub mod test_support;
