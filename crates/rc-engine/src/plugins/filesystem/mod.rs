//! The trees of file-system plugins as backends (RC-120-41): `<scheme>:///<path>` in a panel, a
//! job, the viewer and MCP, as a server's files are (`docs/plugins.md`, "File system (WFX) and
//! connection types").
//!
//! - `desk.rs`, `known.rs` - which trees there are: the installed, enabled file-system plugins and
//!   the connections of connection plugins (RC-130-09), each with its scheme; `place.rs` - how a
//!   location names one; `ending.rs` - what happens to the panels and jobs of one that ends.
//! - `store.rs`, `session.rs`, `pool.rs`, `call.rs` - the plugin's instances: at most as many at once as the
//!   manifest allows, listings before transfers, each call in a task of its own.
//! - `vfs.rs` - the [`rc_vfs::Vfs`] over them, with `listing.rs` (what a hostile folder may say),
//!   `read.rs` (windows of at most 16 MiB), `write.rs` (a source fed by the job's stream),
//!   `versions.rs` (the steps that act on one version of a file, RC-130-13) and `errors.rs`
//!   (failures, with the plugin's own words).
//!
//! **Who is asked.** A tree has two backends. The one registered everywhere asks nobody: MCP,
//! nested archives, background checks and jobs MCP submitted run on it. The person at the window
//! is asked only through `rc_vfs::Vfs::attended`, which [`crate::Engine`] takes for a command of
//! the window and the queue for a job of the window.

mod attributes;
mod call;
#[cfg(test)]
mod connection_tests;
mod desk;
mod ending;
mod errors;
mod known;
mod listing;
mod place;
mod pool;
mod read;
mod session;
mod store;
#[cfg(any(test, feature = "test-support"))]
pub mod test_support;
mod versions;
mod vfs;
mod write;

pub(crate) use desk::TreeDesk;
pub use known::PluginTree;
pub(crate) use place::{same_scheme, tree_drive_id};
