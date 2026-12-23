//! What the desk knows (`desk.rs`): the trees there are with what each was made from, the
//! connections that cannot be opened, and whose the schemes are.

use std::{path::PathBuf, sync::Arc};

use rc_db::{PluginConnection, PluginConnectionId};
use rc_plugin_host::{InstalledPlugin, PluginType};
use rc_vfs::{BackendId, VfsPath};

use super::{place::same_scheme, store::Compiled, vfs::TreeVfs};
use crate::plugin_connections::same_reach;

/// A tree the drive bar offers: an installed, enabled file-system plugin, or a connection of a
/// connection plugin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginTree {
    /// The plugin's id.
    pub plugin: String,
    /// The plugin's name; a connection's own.
    pub name: String,
    /// What its locations start with, without `://`.
    pub scheme: String,
    /// The backend its locations are on, which its stores are kept by.
    pub backend: BackendId,
    /// The drive bar has it while no tab shows it too: a plugin's own tree, and a connection at
    /// the root level of the connection manager, as a server there.
    pub pinned: bool,
}

impl PluginTree {
    /// The tree's top.
    #[must_use]
    pub fn root(&self) -> VfsPath {
        VfsPath {
            backend: self.backend.clone(),
            path: PathBuf::from("/"),
        }
    }
}

/// One tree and what it was made from.
pub(super) struct Planted {
    pub(super) shown: PluginTree,
    pub(super) package: Option<Arc<InstalledPlugin>>,
    pub(super) settings: Vec<(String, String)>,
    /// The connection it is, as stored when it was made; `None` for a plugin's own tree.
    pub(super) connection: Option<PluginConnection>,
    /// The package compiled, which its other connections use too.
    pub(super) compiled: Arc<Compiled>,
    /// The connection was saved since: a new secret alone shows in nothing else.
    pub(super) stale: bool,
    pub(super) vfs: TreeVfs,
}

impl Planted {
    pub(super) fn is_of(&self, package: &InstalledPlugin) -> bool {
        self.package.as_ref().is_some_and(|own| {
            own.manifest.id == package.manifest.id
                && own.manifest.version == package.manifest.version
                && own.component == package.component
        })
    }

    /// Whether its stores still serve `wanted`; another name or folder ends none.
    pub(super) fn serves(&self, wanted: &Wanted) -> bool {
        let same = match (&self.connection, &wanted.connection) {
            (Some(own), Some(wanted)) => same_reach(own, wanted),
            (own, wanted) => own.is_none() && wanted.is_none(),
        };
        !self.stale
            && self.shown.backend == wanted.shown.backend
            && self.is_of(&wanted.package)
            && same
    }
}

/// A tree there is to be.
pub(super) struct Wanted {
    pub(super) shown: PluginTree,
    pub(super) package: Arc<InstalledPlugin>,
    pub(super) settings: Vec<(String, String)>,
    pub(super) connection: Option<PluginConnection>,
}

/// A connection that cannot be opened, and the code of why.
pub(super) struct Closed {
    pub(super) shown: PluginTree,
    pub(super) reason: &'static str,
}

/// A scheme and whose it is.
#[derive(Clone)]
pub(super) struct Scheme {
    pub(super) name: String,
    pub(super) plugin: String,
    /// Its locations name a connection.
    pub(super) connections: bool,
}

/// What was read last.
#[derive(Default)]
pub(super) struct Known {
    pub(super) trees: Vec<Planted>,
    pub(super) closed: Vec<Closed>,
    pub(super) schemes: Vec<Scheme>,
}

impl Known {
    /// The backend of the tree `backend` names, the one that asks nobody.
    pub(super) fn vfs(&self, backend: &BackendId) -> Option<TreeVfs> {
        let tree = self
            .trees
            .iter()
            .find(|tree| tree.shown.backend == *backend);
        tree.map(|tree| tree.vfs.clone())
    }

    pub(super) fn shown(&self) -> impl Iterator<Item = &PluginTree> {
        let closed = self.closed.iter().map(|closed| &closed.shown);
        self.trees.iter().map(|tree| &tree.shown).chain(closed)
    }
}

/// The tree `path` lies in, also inside an archive there.
pub(super) fn tree_of(path: &VfsPath) -> Option<&BackendId> {
    match &path.backend {
        BackendId::Archive { outer, .. } => tree_of(outer),
        tree @ BackendId::Plugin { .. } => Some(tree),
        _ => None,
    }
}

pub(super) fn is_connection(backend: &BackendId) -> bool {
    matches!(
        backend,
        BackendId::Plugin {
            connection_id: Some(_),
            ..
        }
    )
}

/// The backend of `plugin`'s own tree, or of its connection `id`.
pub(super) fn tree_backend(plugin: &str, id: Option<PluginConnectionId>) -> BackendId {
    BackendId::Plugin {
        plugin: plugin.to_owned(),
        connection_id: id.map(|id| id.0),
    }
}

pub(super) fn reasons_of(closed: &[Closed]) -> Vec<&'static str> {
    closed.iter().map(|closed| closed.reason).collect()
}

/// The schemes of `packages`: of those switched on, then of connection plugins switched off, whose
/// locations are to say so; for a connection whose plugin is gone the plugin's id stands in.
/// Installing refuses a scheme that is taken; of two packages put there by hand the second has none.
pub(super) fn schemes_of(
    packages: &[InstalledPlugin],
    connections: &[PluginConnection],
) -> Vec<Scheme> {
    let mut schemes: Vec<Scheme> = Vec::new();
    let kind = |package: &InstalledPlugin| package.manifest.plugin_type == PluginType::Connection;
    let on = packages.iter().filter(|package| package.enabled);
    let off = packages
        .iter()
        .filter(|package| !package.enabled && kind(package));
    for package in on.chain(off) {
        let Some(section) = package.manifest.filesystem.as_ref() else {
            continue;
        };
        if let Some(first) = schemes
            .iter()
            .find(|scheme| same_scheme(&scheme.name, &section.scheme))
        {
            tracing::warn!(
                plugin = %package.manifest.id,
                first = %first.plugin,
                "two plugins have one scheme; the second one's tree is left out"
            );
            continue;
        }
        schemes.push(Scheme {
            name: section.scheme.clone(),
            plugin: package.manifest.id.clone(),
            connections: kind(package),
        });
    }
    for connection in connections {
        if !schemes
            .iter()
            .any(|scheme| scheme.plugin == connection.plugin_id)
        {
            schemes.push(Scheme {
                name: connection.plugin_id.clone(),
                plugin: connection.plugin_id.clone(),
                connections: true,
            });
        }
    }
    schemes
}
