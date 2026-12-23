//! What a tree's end means for the window: its panels go home, the archives open in it close, and as
//! rCommander ends the plugins' transfers are cancelled in time to take back what they sent. And
//! which connections the tabs show, which the drive bar has as long as one does.

use std::{sync::Arc, time::Duration};

use rc_vfs::{BackendId, VfsPath};

use super::{
    known::{Planted, is_connection, tree_of},
    pool::Pool,
};
use crate::{Engine, EngineEvent, PanelId, recover::LockOrRecover as _};

/// How long the plugins' transfers may take to end once rCommander does; the window gives all of
/// its last steps five seconds together.
const LEAVING: Duration = Duration::from_secs(3);

impl Engine {
    /// In a task of its own: showing a folder may ask for the trees, and nobody waits for it here.
    pub(super) fn send_home(&self, gone: Vec<BackendId>) {
        let engine = self.clone();
        tokio::spawn(async move {
            for tree in gone {
                engine.leave_tree_of(&tree).await;
            }
            engine.publish(EngineEvent::Drives);
        });
    }

    /// Lets go of the archives open in trees that ended: they read through stores that are gone.
    pub(super) fn close_archives_in(&self, gone: &[Planted]) {
        if gone.is_empty() {
            return;
        }
        let closed: Vec<BackendId> = {
            let mut open = self.inner.archives.lock();
            let (inside, other): (Vec<_>, Vec<_>) = open.drain(..).partition(|(id, _)| {
                matches!(id, BackendId::Archive { outer, .. }
                    if tree_of(outer)
                        .is_some_and(|in_it| gone.iter().any(|tree| tree.shown.backend == *in_it)))
            });
            open.extend(other);
            inside.into_iter().map(|(id, _)| id).collect()
        };
        for id in closed {
            self.inner.ops.unregister(&id);
        }
    }

    /// The panels that show `tree` go to the home folder; a locked tab opens it
    /// beside itself, as [`Engine::leave_server`] does.
    pub(super) async fn leave_tree_of(&self, tree: &BackendId) {
        let Some(home) = directories::BaseDirs::new().map(|dirs| VfsPath::local(dirs.home_dir()))
        else {
            return;
        };
        for panel in PanelId::BOTH {
            let shows = tree_of(&self.state().panel(panel).path) == Some(tree);
            if shows && let Err(error) = self.show_path(panel, home.clone()).await {
                tracing::warn!(
                    code = error.code(),
                    "a panel stays on a plugin's tree that is gone"
                );
            }
        }
    }

    /// Tells the drive bar when the connections tabs show are others than before; in a task of its
    /// own, for the panels' state may be held where a change is announced.
    pub(super) fn open_trees_soon(&self) {
        let any = self
            .inner
            .trees
            .known()
            .shown()
            .any(|tree| is_connection(&tree.backend));
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        if any {
            let engine = self.clone();
            runtime.spawn(async move {
                let now = engine.open_trees();
                let told = std::mem::replace(
                    &mut *engine.inner.trees.open.lock_or_recover("trees.open"),
                    now.clone(),
                );
                if told != now {
                    engine.publish(EngineEvent::Drives);
                }
            });
        }
    }

    /// The connections a tab of either panel shows, also inside an archive there.
    pub(crate) fn open_trees(&self) -> Vec<BackendId> {
        let state = self.state();
        let mut open: Vec<BackendId> = Vec::new();
        for panel in PanelId::BOTH {
            let shown = std::iter::once(&state.panel(panel).path);
            let tabs = state.tabs.set(panel).tabs().iter().map(|tab| &tab.path);
            for tree in shown.chain(tabs).filter_map(tree_of) {
                if is_connection(tree) && !open.contains(tree) {
                    open.push(tree.clone());
                }
            }
        }
        open
    }

    /// The plugins' running transfers end as rCommander does (RC-130-09): their jobs are
    /// cancelled, the calls that read or write are stopped, and the plugin gets [`LEAVING`] to take
    /// back what it sent - an upload in parts leaves no parts behind at the server - also what it
    /// could not take back before. Then every tree ends.
    pub(crate) async fn end_plugin_trees(&self) {
        let pools: Vec<Arc<Pool>> = {
            let known = self.inner.trees.known();
            let trees = known.trees.iter();
            trees.map(|tree| Arc::clone(&tree.vfs.tree.pool)).collect()
        };
        for job in self.inner.ops.jobs() {
            let lane = job.kind.lane().and_then(tree_of);
            if !job.state.is_finished() && lane.is_some() {
                let _ = self.inner.ops.cancel(job.id);
            }
        }
        // A part on its way hears of it now, not when its source is read next.
        for pool in &pools {
            pool.leave();
        }
        let over = async {
            while pools.iter().any(|pool| !pool.idle()) {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        };
        if tokio::time::timeout(LEAVING, over).await.is_err() {
            tracing::warn!("a plugin's transfer did not end in time; stopped");
        }
        for pool in pools {
            pool.end();
        }
    }
}
