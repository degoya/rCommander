//! How a written location names a place in a plugin's tree and how a place is written, and the
//! backend behind one.
//!
//! `<scheme>:///<path>` lies in a file-system plugin's own tree, `<scheme>://<connection>/<path>`
//! in the tree of a connection (RC-130-09), named by its number: a name may be there twice and may
//! change. A connection plugin has no tree without one, so its scheme alone names nothing.

use std::{path::PathBuf, sync::Arc};

use rc_db::{PluginConnectionError, PluginConnectionId};
use rc_vfs::{BackendId, Vfs, VfsError, VfsPath};

use super::known::{tree_backend, tree_of};
use crate::{
    Engine, EngineError,
    plugins::{PLUGIN_CONNECTION_NEEDED, PLUGIN_TREE_MISSING},
    remote::{fold, location, split_location},
};

/// The drive bar's id of the tree of `plugin`, or of its connection.
pub(crate) fn tree_drive_id(plugin: &str, connection: Option<i64>) -> String {
    match connection {
        None => format!("plugin:{plugin}"),
        Some(connection) => format!("plugin:{plugin}:{connection}"),
    }
}

/// Schemes are compared as a person types them.
pub(crate) fn same_scheme(one: &str, other: &str) -> bool {
    one.eq_ignore_ascii_case(other)
}

fn refused(path: PathBuf, code: &'static str) -> EngineError {
    EngineError::Vfs(VfsError::Plugin {
        path,
        code,
        said: None,
    })
}

/// The id a location writes; digits alone, as [`location`] writes it.
fn connection_id(written: &str) -> Option<PluginConnectionId> {
    let digits = !written.is_empty() && written.bytes().all(|byte| byte.is_ascii_digit());
    digits
        .then(|| written.parse().ok())
        .flatten()
        .map(PluginConnectionId)
}

impl Engine {
    /// The backend of `path` in a plugin's tree, the one that asks nobody.
    ///
    /// # Errors
    ///
    /// `plugin_tree_missing`: no installed, enabled plugin has the tree. For a connection the code
    /// of why it cannot be opened, or `plugin_connection_not_found`.
    pub(crate) fn tree_vfs(&self, path: &VfsPath) -> Result<Arc<dyn Vfs>, EngineError> {
        let known = self.inner.trees.known();
        if let Some(tree) = known.vfs(&path.backend) {
            return Ok(Arc::new(tree));
        }
        let mut closed = known.closed.iter();
        if let Some(closed) = closed.find(|closed| closed.shown.backend == path.backend) {
            return Err(refused(path.path.clone(), closed.reason));
        }
        match path.backend {
            BackendId::Plugin {
                connection_id: Some(id),
                ..
            } => Err(PluginConnectionError::NotFound {
                id: PluginConnectionId(id),
            }
            .into()),
            _ => Err(refused(path.path.clone(), PLUGIN_TREE_MISSING)),
        }
    }

    /// Reads the trees first where `path` lies in one: a stored tab or a job's place may name it
    /// before anything else asked for the plugins.
    pub(crate) async fn tree_ready(&self, path: &VfsPath) {
        if tree_of(path).is_some() {
            self.read_trees().await;
        }
    }

    /// The tree of `path` ready for its first call: a connection's address, certificate and secrets
    /// are put together here, in the call that wants them, so a locked vault is told as it is.
    ///
    /// # Errors
    ///
    /// As [`Engine::tree_vfs`]; for a connection `vault_locked` and what else keeps its secrets
    /// away.
    pub(crate) async fn open_tree(&self, path: &VfsPath) -> Result<Arc<dyn Vfs>, EngineError> {
        let tree = self.inner.trees.known().vfs(&path.backend);
        let Some(tree) = tree else {
            return self.tree_vfs(path);
        };
        tree.tree.pool.opener.prepare().await?;
        Ok(Arc::new(tree))
    }

    /// `vfs` as a command of the window gets it: a plugin's tree may ask the person there. A call
    /// of MCP keeps the one that asks nobody.
    pub(crate) fn attended(&self, vfs: Arc<dyn Vfs>) -> Arc<dyn Vfs> {
        if crate::read_guard::from_mcp() {
            return vfs;
        }
        vfs.attended().unwrap_or(vfs)
    }

    /// The backend of `path` for a command of the window: [`Engine::attended`].
    pub(crate) fn attended_vfs(&self, path: &VfsPath) -> Result<Arc<dyn Vfs>, EngineError> {
        Ok(self.attended(self.vfs(path)?))
    }

    /// `target` as a location of a tree: `<scheme>:///<path>` of an enabled plugin, or
    /// `<scheme>://<connection>/<path>`; `None` for every other text.
    pub async fn locate_tree(&self, target: &str) -> Option<VfsPath> {
        self.place_in_tree(target).await?.ok()
    }

    /// [`Engine::locate_tree`], and why a location with a connection plugin's scheme names nothing.
    /// A connection that cannot be opened is a place all the same: opening it says why.
    pub(crate) async fn place_in_tree(&self, target: &str) -> Option<Result<VfsPath, EngineError>> {
        let (written, rest) = target.split_once("://")?;
        // A scheme, or the id of a plugin that is gone.
        let named = (2..=64).contains(&written.len())
            && written
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_'));
        if !named {
            return None;
        }
        self.read_trees().await;
        let known = self.inner.trees.known();
        let scheme = known
            .schemes
            .iter()
            .find(|scheme| same_scheme(&scheme.name, written))?;
        if !scheme.connections {
            return Some(Ok(VfsPath {
                backend: tree_backend(&scheme.plugin, None),
                path: fold(rest),
            }));
        }
        let (host, path) = split_location(rest);
        let path = path.unwrap_or_else(|| PathBuf::from("/"));
        let Some(id) = connection_id(host) else {
            return Some(Err(refused(path, PLUGIN_CONNECTION_NEEDED)));
        };
        let backend = tree_backend(&scheme.plugin, Some(id));
        let there = known.shown().any(|tree| tree.backend == backend);
        Some(if there {
            Ok(VfsPath { backend, path })
        } else {
            Err(PluginConnectionError::NotFound { id }.into())
        })
    }

    /// `<scheme>:///<path>` of `path`, or `<scheme>://<connection>/<path>`, where it lies in a tree
    /// itself; of a plugin that is gone its id stands for the scheme nobody knows any more.
    #[must_use]
    pub fn tree_location(&self, path: &VfsPath) -> Option<String> {
        let BackendId::Plugin {
            plugin,
            connection_id,
        } = &path.backend
        else {
            return None;
        };
        let known = self.inner.trees.known();
        let scheme = known
            .schemes
            .iter()
            .find(|scheme| scheme.plugin == *plugin)
            .map_or(plugin.as_str(), |scheme| scheme.name.as_str());
        let connection = connection_id.map(|id| id.to_string()).unwrap_or_default();
        Some(location(&format!("{scheme}://"), &connection, &path.path))
    }
}
