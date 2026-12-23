//! Which plugin trees there are, and their coming and going with the plugins.
//!
//! The list is read from the installed plugins - each verified in full - once per change of
//! theirs, in the background as a change is announced and at the latest when a location of a tree
//! is wanted. A tree outlives every change that is none of its own: what a tree in memory holds is
//! gone with its stores. New settings alone let the stores in use finish and make the next ones
//! anew; a plugin switched off, removed or updated ends them, and its panels go home.
//!
//! A connection plugin has no tree of its own but one per connection that can be opened
//! (RC-130-09, `plugin_connections.rs`), each with stores of its own. A connection changed gets
//! new ones and its panels stay; one removed, or not ready any more, ends as a plugin's tree does.
//! One that is not ready is known with its reason (`known.rs`). How a location names a tree is
//! `place.rs`, what its end means for the window `ending.rs`.

use std::sync::{
    Arc, Mutex, MutexGuard,
    atomic::{AtomicU64, Ordering},
};

use rc_db::PluginConnectionId;
use rc_ops::Backend;
use rc_plugin_api::filesystem::FilesystemFeature;
use rc_plugin_host::{InstalledPlugin, PluginType};
use rc_vfs::{BackendId, TreeFeatures};

use super::{
    known::{
        Closed, Known, Planted, PluginTree, Scheme, Wanted, is_connection, reasons_of, schemes_of,
        tree_backend,
    },
    pool::{Pool, Times},
    store::{Compiled, Opener, Package},
    vfs::{Attend, Tree, TreeVfs},
};
use crate::{
    Engine, EngineEvent, PanelChange,
    plugin_connections::unready,
    plugins::{PLUGIN_MISSING, stored_plugin_settings},
    recover::LockOrRecover as _,
    settings::PLUGINS_ENABLED_KEY,
};

/// The trees the engine knows.
#[derive(Default)]
pub(crate) struct TreeDesk {
    known: Mutex<Known>,
    /// Counts the changes of the plugins.
    changes: AtomicU64,
    /// The change the trees were read after, and the turn of who reads them.
    read: tokio::sync::Mutex<Option<u64>>,
    /// The connections tabs show, as the drive bar was told last.
    pub(super) open: Mutex<Vec<BackendId>>,
}

impl TreeDesk {
    pub(super) fn known(&self) -> MutexGuard<'_, Known> {
        self.known.lock_or_recover("trees.known")
    }
}

fn features_of(package: &InstalledPlugin) -> Option<(TreeFeatures, bool, bool)> {
    let section = package.manifest.filesystem.as_ref()?;
    let has = |feature| section.has(feature);
    let features = TreeFeatures {
        write: has(FilesystemFeature::Write),
        append: has(FilesystemFeature::Append),
        rename: has(FilesystemFeature::Rename),
        rename_folders: has(FilesystemFeature::RenameFolders),
        mkdir: has(FilesystemFeature::Mkdir),
        delete: has(FilesystemFeature::Delete),
        set_attributes: has(FilesystemFeature::SetAttributes),
        whole_writes: has(FilesystemFeature::WholeWrites),
    };
    Some((
        features,
        has(FilesystemFeature::SetMtime),
        has(FilesystemFeature::FreeSpace),
    ))
}

impl Engine {
    /// The trees there are, read again first where the plugins changed.
    pub(crate) async fn plugin_trees(&self) -> Vec<PluginTree> {
        self.read_trees().await;
        self.known_trees()
    }

    /// The trees as read last, the connections that are not ready too; the drive bar waits for no
    /// plugin.
    pub(crate) fn known_trees(&self) -> Vec<PluginTree> {
        self.inner.trees.known().shown().cloned().collect()
    }

    /// What the engine's announcements mean for the trees (`Engine::publish`): the plugins changed,
    /// or a tab came to show a connection or left it, which the drive bar has while one does.
    pub(crate) fn tree_notes(&self, event: &EngineEvent) {
        let changed = match event {
            // With the vault the connections' secrets went.
            EngineEvent::PluginsChanged | EngineEvent::VaultRemoved => true,
            EngineEvent::SettingChanged { key } => key == PLUGINS_ENABLED_KEY,
            EngineEvent::Panel {
                change: PanelChange::Navigated | PanelChange::Tabs,
                ..
            } => {
                self.open_trees_soon();
                false
            }
            _ => false,
        };
        if changed {
            self.inner.trees.changes.fetch_add(1, Ordering::SeqCst);
            self.read_trees_soon();
        }
    }

    /// Connection `id` was saved or deleted: its tree is made anew or ends. Where it is `reached`
    /// otherwise than before - or not at all - no call goes on with what it was made from.
    pub(crate) fn plugin_connection_changed(&self, id: PluginConnectionId, reached: bool) {
        for tree in &mut self.inner.trees.known().trees {
            let own = tree.connection.as_ref();
            if reached && own.is_some_and(|connection| connection.id == id) {
                tree.stale = true;
                tree.vfs.tree.pool.end();
            }
        }
        self.inner.trees.changes.fetch_add(1, Ordering::SeqCst);
        self.publish(EngineEvent::PluginConnections);
        self.read_trees_soon();
    }

    /// A connection is stored otherwise than its tree was made from - another window's doing: the
    /// trees are read again.
    pub(super) fn trees_outdated(&self) {
        self.inner.trees.changes.fetch_add(1, Ordering::SeqCst);
        self.read_trees_soon();
    }

    /// Connections went with their folder: their trees end before this returns.
    pub(crate) async fn plugin_connections_gone(&self) {
        self.inner.trees.changes.fetch_add(1, Ordering::SeqCst);
        self.publish(EngineEvent::PluginConnections);
        self.read_trees().await;
    }

    /// Makes the trees those of the plugins and connections there are now; one reader at a time.
    pub(super) async fn read_trees(&self) {
        // Before the engine knows its plugin folder a listing says nothing.
        if self.plugins_data_dir().is_none() {
            return;
        }
        let desk = &self.inner.trees;
        let mut read = desk.read.lock().await;
        let now = desk.changes.load(Ordering::SeqCst);
        if *read == Some(now) {
            return;
        }
        let connections = match self.db() {
            Ok(db) => match db.plugin_connections().await {
                Ok(connections) => connections,
                Err(error) => {
                    // Nothing is known of them: none ends for it, and the next reader asks again.
                    tracing::warn!(code = error.code(), "the plugin connections cannot be read");
                    return;
                }
            },
            Err(_) => Vec::new(),
        };
        let mut packages = self.installed_plugins().await;
        packages.retain(|package| package.manifest.filesystem.is_some());
        let schemes = schemes_of(&packages, &connections);
        let named = |package: &InstalledPlugin| {
            let own = |scheme: &&Scheme| scheme.plugin == package.manifest.id;
            schemes.iter().find(own).map(|scheme| scheme.name.clone())
        };
        let (mut wanted, mut closed) = (Vec::new(), Vec::new());
        let mut on = Vec::new();
        for package in packages {
            let manifest = &package.manifest;
            let mut settings = Vec::new();
            if package.enabled {
                settings =
                    stored_plugin_settings(self.db().ok(), &manifest.id, &manifest.settings).await;
            }
            on.push((Arc::new(package), settings));
        }
        for (package, settings) in &on {
            let own = package.manifest.plugin_type == PluginType::Filesystem;
            if let Some(scheme) = named(package).filter(|_| own && package.enabled) {
                wanted.push(Wanted {
                    shown: PluginTree {
                        plugin: package.manifest.id.clone(),
                        name: package.manifest.name.clone(),
                        scheme,
                        backend: tree_backend(&package.manifest.id, None),
                        pinned: true,
                    },
                    package: Arc::clone(package),
                    settings: settings.clone(),
                    connection: None,
                });
            }
        }
        for connection in connections {
            let of = on.iter().find(|(package, _)| {
                package.manifest.id == connection.plugin_id
                    && package.manifest.plugin_type == PluginType::Connection
            });
            let scheme = of.and_then(|(package, _)| named(package));
            let shown = PluginTree {
                plugin: connection.plugin_id.clone(),
                name: connection.name.clone(),
                scheme: scheme.unwrap_or_else(|| connection.plugin_id.clone()),
                backend: tree_backend(&connection.plugin_id, Some(connection.id)),
                pinned: connection.folder_id.is_none(),
            };
            let reason = unready(&connection, of.map(|(package, _)| package.as_ref()));
            match (reason, of) {
                (None, Some((package, settings))) => wanted.push(Wanted {
                    shown,
                    package: Arc::clone(package),
                    settings: settings.clone(),
                    connection: Some(connection),
                }),
                (reason, _) => closed.push(Closed {
                    shown,
                    reason: reason.unwrap_or(PLUGIN_MISSING),
                }),
            }
        }
        *read = Some(now);
        let connected = schemes.iter().any(|scheme| scheme.connections);
        if let Some(gone) = self.plant(wanted, closed, schemes) {
            if connected || gone.iter().any(is_connection) {
                self.publish(EngineEvent::PluginConnections);
            }
            self.send_home(gone);
        }
    }

    /// Takes the trees of `wanted` over; the trees the panels leave, `None` where nothing changed.
    fn plant(
        &self,
        wanted: Vec<Wanted>,
        closed: Vec<Closed>,
        schemes: Vec<Scheme>,
    ) -> Option<Vec<BackendId>> {
        let mut known = self.inner.trees.known();
        let named = |known: &Known| -> Vec<PluginTree> { known.shown().cloned().collect() };
        let (names, reasons) = (named(&known), reasons_of(&known.closed));
        let mut before = std::mem::take(&mut known.trees);
        let mut kept: Vec<Planted> = Vec::new();
        let mut made = false;
        for wanted in wanted {
            if let Some(at) = before.iter().position(|tree| tree.serves(&wanted)) {
                let mut tree = before.remove(at);
                if tree.settings != wanted.settings {
                    tree.vfs.tree.pool.renew();
                    tree.settings = wanted.settings;
                }
                (tree.shown, tree.connection) = (wanted.shown, wanted.connection);
                kept.push(tree);
                continue;
            }
            made = true;
            let compiled = before
                .iter()
                .chain(&kept)
                .find(|tree| tree.is_of(&wanted.package))
                .map(|tree| Arc::clone(&tree.compiled))
                .unwrap_or_default();
            kept.extend(self.planted(wanted, compiled));
        }
        let ended = before;
        for tree in &ended {
            tree.vfs.tree.pool.end();
            self.inner.ops.unregister(&tree.shown.backend);
        }
        self.close_archives_in(&ended);
        for tree in &kept {
            self.inner.ops.register(
                tree.shown.backend.clone(),
                Backend::new(Arc::new(tree.vfs.clone())),
            );
        }
        // A changed connection's panels stay: it is the same place, reached anew.
        let stays = |tree: &Planted| {
            tree.connection.is_some()
                && kept
                    .iter()
                    .any(|now| now.shown.backend == tree.shown.backend)
        };
        let gone: Vec<BackendId> = ended
            .iter()
            .filter(|tree| !stays(tree))
            .map(|tree| tree.shown.backend.clone())
            .collect();
        *known = Known {
            trees: kept,
            closed,
            schemes,
        };
        let changed = made
            || !ended.is_empty()
            || named(&known) != names
            || reasons_of(&known.closed) != reasons;
        drop(known);
        changed.then_some(gone)
    }

    fn planted(&self, wanted: Wanted, compiled: Arc<Compiled>) -> Option<Planted> {
        let Wanted {
            shown,
            package,
            settings,
            connection,
        } = wanted;
        let (features, set_mtime, free_space) = features_of(&package)?;
        let section = package.manifest.filesystem.as_ref()?;
        let limit = usize::try_from(package.manifest.limits.max_concurrent).unwrap_or(1);
        let opener = Arc::new(Package::new(
            Arc::downgrade(&self.inner),
            Arc::clone(&package),
            connection.clone(),
            Arc::clone(&compiled),
        ));
        let tree = Tree {
            plugin: shown.plugin.clone(),
            features,
            set_mtime,
            free_space,
            case_sensitive: section.case_sensitive,
            pool: Pool::new(opener as Arc<dyn Opener>, limit, Times::default()),
            attend: self.attend(&shown.plugin),
        };
        Some(Planted {
            shown,
            settings,
            connection,
            compiled,
            stale: false,
            vfs: TreeVfs::quiet(Arc::new(tree)),
            package: Some(package),
        })
    }

    /// Who answers `plugin`'s questions during a call of the window.
    fn attend(&self, plugin: &str) -> Attend {
        let (engine, plugin) = (Arc::downgrade(&self.inner), plugin.to_owned());
        Arc::new(move || match engine.upgrade() {
            Some(inner) => Engine { inner }.plugin_asker(&plugin),
            None => Arc::new(rc_plugin_host::NobodyAsks),
        })
    }

    /// Has the trees read in the background where the plugins changed since: the drive bar is
    /// told when they are there (`EngineEvent::Drives`).
    pub(crate) fn read_trees_soon(&self) {
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            let engine = self.clone();
            runtime.spawn(async move { engine.read_trees().await });
        }
    }
}

#[cfg(any(test, feature = "test-support"))]
impl Engine {
    /// Puts a tree over `opener` where an installed plugin's would be.
    pub(super) fn plant_for_test(
        &self,
        shown: PluginTree,
        features: TreeFeatures,
        opener: Arc<dyn Opener>,
        attend: Attend,
    ) {
        let tree = Tree {
            plugin: shown.plugin.clone(),
            features,
            set_mtime: true,
            free_space: true,
            case_sensitive: true,
            pool: Pool::new(opener, 2, Times::default()),
            attend,
        };
        let vfs = TreeVfs::quiet(Arc::new(tree));
        self.inner
            .ops
            .register(shown.backend.clone(), Backend::new(Arc::new(vfs.clone())));
        let BackendId::Plugin { connection_id, .. } = &shown.backend else {
            panic!("a plugin's tree");
        };
        let mut known = self.inner.trees.known();
        known.schemes.push(Scheme {
            name: shown.scheme.clone(),
            plugin: shown.plugin.clone(),
            connections: connection_id.is_some(),
        });
        known.trees.push(Planted {
            shown,
            package: None,
            settings: Vec::new(),
            connection: None,
            compiled: Arc::default(),
            stale: false,
            vfs,
        });
    }

    /// No tree uses a store again: the next call opens a further one.
    #[cfg(test)]
    pub(crate) fn retire_stores_for_test(&self) {
        for tree in &self.inner.trees.known().trees {
            tree.vfs.tree.pool.retire();
        }
    }

    /// The plugins changed and none of the trees is installed any more.
    #[cfg(test)]
    pub(crate) async fn uproot_for_test(&self) {
        if let Some(gone) = self.plant(Vec::new(), Vec::new(), Vec::new()) {
            for tree in gone {
                self.leave_tree_of(&tree).await;
            }
        }
    }
}

#[cfg(test)]
#[path = "desk_tests.rs"]
mod tests;
