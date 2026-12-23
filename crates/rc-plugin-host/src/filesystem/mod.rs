//! The file-system kind (RC-120-41; Total Commander's WFX): a plugin with a tree of its own,
//! and the seam the connection kind (RC-130-09), the same tree on the server of a connection, is
//! built on.
//!
//! What both kinds share is `tree.rs` ([`Tree`]: compile, link, open a store) with `guest.rs` (the
//! `filesystem` export), `session.rs` (the calls), `questions.rs` (`ask`) and `validate.rs`. A kind
//! adds what it links beside them and what it puts into a fresh store; for a file system that is
//! nothing.
//!
//! What a plugin answers is untrusted. This crate holds counts, sizes and lengths, times and
//! attribute bits (`validate.rs`); what a name means - a `/` or `\` in it, `.` and `..`, control and
//! direction characters, an empty one, two of one name - is decided by the engine's `Vfs` backend,
//! which gets every name as the plugin answered it (`docs/plugins.md`, "File system (WFX) and
//! connection types").

use std::sync::{Arc, atomic::AtomicBool};

use rc_plugin_api::filesystem::FilesystemFeature;
use rc_plugin_types::Failure;

use crate::{
    ExecutionLog, PluginHealth, PluginIdentity,
    manifest::{PluginManifest, PluginType},
    runtime::settings_granted,
};

mod ask;
mod connection;
mod guest;
mod link;
mod questions;
mod session;
mod tree;
mod validate;

pub use ask::{Asker, NobodyAsks};
use connection::Access;
pub use connection::{ConnectionOptions, ConnectionPlugin};
pub(crate) use questions::Questions;
pub use session::FilesystemSession;
use tree::{Kind, Tree};

/// What the engine decides about a tree's calls, and where its records and its health live.
#[derive(Clone, Debug, Default)]
pub struct FilesystemOptions {
    pub log: Arc<ExecutionLog>,
    /// Shared by every version of the plugin, so a suspension holds across them.
    pub health: Arc<PluginHealth>,
    /// The person's stored values of the plugin's own settings, as for a viewer (RC-100-14).
    pub settings: Vec<(String, String)>,
}

/// A plugin's tree of files, ready to open stores over it: a file system plugin compiled and linked,
/// or one connection of a connection plugin ([`ConnectionPlugin::connect`]).
pub struct FilesystemPlugin {
    tree: Arc<Tree>,
    /// A connection's fields and network; `None` for a file system, which has neither.
    access: Option<Access>,
}

impl FilesystemPlugin {
    /// Compiles a verified package's component against the file-system world.
    ///
    /// # Errors
    ///
    /// As every kind: an invalid manifest or a component of another world (`plugin_invalid`), an
    /// import the manifest does not grant (`plugin_denied`). Compiling takes Cranelift's time on a
    /// cache miss; call it off the UI thread.
    pub fn new(
        manifest: &PluginManifest,
        component: &[u8],
        options: FilesystemOptions,
    ) -> Result<Self, Failure> {
        let kind = Kind {
            plugin_type: PluginType::Filesystem,
            name: "filesystem",
            link: |linker, manifest| {
                link::link_tree(linker, &manifest.api_version, settings_granted(manifest))
            },
        };
        Tree::new(manifest, component, options, &kind).map(|tree| Self {
            tree: Arc::new(tree),
            access: None,
        })
    }

    #[must_use]
    pub fn identity(&self) -> &PluginIdentity {
        &self.tree.calls.identity
    }

    /// The failure count and suspension; the person's Resume is [`PluginHealth::resume`].
    #[must_use]
    pub fn health(&self) -> &Arc<PluginHealth> {
        &self.tree.calls.health
    }

    #[must_use]
    pub fn execution_log(&self) -> &Arc<ExecutionLog> {
        &self.tree.calls.log
    }

    /// `[filesystem] scheme`: what the tree's paths start with.
    #[must_use]
    pub fn scheme(&self) -> &str {
        &self.tree.section.scheme
    }

    /// Whether the manifest's `features` name `feature`.
    #[must_use]
    pub fn has(&self, feature: FilesystemFeature) -> bool {
        self.tree.section.has(feature)
    }

    /// Whether names that differ only in case are different entries.
    #[must_use]
    pub fn case_sensitive(&self) -> bool {
        self.tree.section.case_sensitive
    }

    /// How many stores may serve the tree at once: `[limits] max_concurrent`. Stores share no
    /// memory, so a plugin that holds its tree in memory says 1.
    #[must_use]
    pub fn max_concurrent(&self) -> usize {
        usize::try_from(self.tree.calls.sandbox.max_concurrent()).unwrap_or(1)
    }

    /// Opens a store over the tree; no export of the plugin is called yet. `cancel` is the
    /// caller's flag (see [`FilesystemSession`]).
    ///
    /// # Errors
    ///
    /// `plugin_suspended`, or what stopped the component's start.
    pub async fn open(&self, cancel: Arc<AtomicBool>) -> Result<FilesystemSession, Failure> {
        self.tree
            .open(cancel, |state| {
                if let Some(access) = &self.access {
                    access.prepare(state);
                }
            })
            .await
    }
}

#[cfg(test)]
#[path = "filesystem_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "hostile_tests.rs"]
mod hostile_tests;

#[cfg(test)]
#[path = "versions_tests.rs"]
mod versions_tests;

#[cfg(test)]
#[path = "ask_tests.rs"]
mod ask_tests;
