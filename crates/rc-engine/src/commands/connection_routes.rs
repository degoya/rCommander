//! What is open on a connection follows the connection (RC-130-23). A session is built to the
//! address, the user, the jump hosts and the proxy the connection had then ([`Route`]). Every
//! change of stored connections - the form, an import, an inventory, a shared credential, a proxy -
//! reads the routes of what is open before it writes ([`Engine::open_routes`]) and hands them to
//! [`Engine::connections_changed`] afterwards: a connection that leads elsewhere now, itself or
//! through a changed jump host or proxy, lets go of its old server.
//!
//! Nothing is cut off: a terminal, a command or a transfer under way ends on the old server, and
//! its session closes with the last channel. What starts afterwards goes to the new one: the
//! panels leave the server as after a disconnect, the port forwards stop, and an agent's
//! permission for the connection ends. A changed name, folder, theme or start directory is no
//! other route.

use std::sync::Arc;

use rc_vfs::BackendId;

use crate::{
    Connection, ConnectionId, Engine, EngineError, EngineEvent, PanelId,
    sessions::{Live, Route, SessionChange},
};

/// The routes of the connections something is open on, read before a change.
#[derive(Default)]
pub(crate) struct OpenRoutes(Vec<(ConnectionId, Route)>);

/// A connection's way as it is stored now.
pub(crate) struct StoredWay {
    /// The connection, with its shared credential's user.
    pub target: Connection,
    /// Its jump hosts, the first one first.
    pub hops: Vec<Connection>,
    pub route: Route,
}

impl Engine {
    /// The route connection `id` has now, its shared credential's user and its proxy included;
    /// `None` for a quick connection, which is stored nowhere and never changes.
    pub(crate) async fn stored_route(
        &self,
        id: ConnectionId,
    ) -> Result<Option<Route>, EngineError> {
        if self.is_quick(id) {
            return Ok(None);
        }
        Ok(Some(self.stored_way(id).await?.route))
    }

    /// The stored route of connection `id` with the server and the jump hosts it was made from:
    /// what is shown of a way is the way that is compared later (RC-130-82).
    pub(crate) async fn stored_way(&self, id: ConnectionId) -> Result<StoredWay, EngineError> {
        let target = self
            .with_shared_user(self.db()?.connection(id).await?)
            .await?;
        let mut hops = Vec::new();
        if target.jump_id.is_some() {
            for hop in self.db()?.jump_chain(id).await? {
                hops.push(self.with_shared_user(hop).await?);
            }
        }
        let proxy = self.proxy_of(&hops, &target).await?;
        let route = Route::to(&hops, &target).behind(proxy.as_ref());
        Ok(StoredWay {
            target,
            hops,
            route,
        })
    }

    /// The routes of every connection a panel shows, a session, a remote backend or a port
    /// forward runs on, or an agent has a permission for.
    pub(crate) async fn open_routes(&self) -> OpenRoutes {
        let mut ids: Vec<ConnectionId> = Vec::new();
        {
            let state = self.state();
            for panel in [PanelId::Left, PanelId::Right] {
                let shown = state.panel(panel).path.backend.connection_id();
                ids.extend(shown.map(ConnectionId));
            }
        }
        let sessions = self.inner.sessions.statuses();
        ids.extend(sessions.into_iter().map(|status| status.connection_id));
        ids.extend(self.running_forwards().iter().map(|run| run.connection_id));
        {
            let open = self.inner.remotes.open();
            let kept = open.keys().filter_map(BackendId::connection_id);
            ids.extend(kept.map(ConnectionId));
        }
        ids.extend(self.granted_connections());
        ids.sort_unstable();
        ids.dedup();
        let mut routes = Vec::with_capacity(ids.len());
        for id in ids {
            // One that does not read has nothing to compare; its next use fails by itself.
            if let Ok(Some(route)) = self.stored_route(id).await {
                routes.push((id, route));
            }
        }
        OpenRoutes(routes)
    }

    /// After a change of the connections `changed`: their remote backends log in again and an
    /// agent's permissions for them end. Of `before`, everything that leads elsewhere now lets go
    /// of its old server, the connections behind a changed jump host included.
    pub(crate) async fn connections_changed(&self, changed: &[ConnectionId], before: OpenRoutes) {
        for id in changed {
            self.forget_remote(*id).await;
            self.revoke_mcp_connection_grants(*id);
        }
        for (id, route) in before.0 {
            let now = match self.stored_route(id).await {
                Ok(now) => now,
                Err(error) => {
                    // Whether it leads elsewhere is not known: nothing is thrown out. The next
                    // use of a session compares again and fails while the route does not read.
                    tracing::warn!(connection = %id, code = error.code(), "a changed connection's route does not read");
                    continue;
                }
            };
            if now.as_ref() == Some(&route) {
                continue;
            }
            let live = self.inner.sessions.slot(id).live();
            if let Some(live) = live.filter(|live| live.route() != now.as_ref()) {
                self.retire_session(id, &live);
            }
            self.stop_forwards(Some(id));
            self.forget_remote(id).await;
            self.revoke_mcp_connection_grants(id);
            self.leave_server(id).await;
        }
    }

    /// Takes `live` out of the pool: the channels open on it stay, and it closes with the last of
    /// them. Its SFTP backends go too, but for the jobs that hold them.
    pub(crate) fn retire_session(&self, id: ConnectionId, live: &Arc<Live>) {
        // Another call may have retired it between the look and now.
        if !self.inner.sessions.slot(id).forget(live) {
            return;
        }
        tracing::debug!(connection = %id, "the connection changed; its session takes no more channels");
        // Marked before the backends go: one opened on it meanwhile is not kept (`keep_sftp`).
        live.retire();
        self.forget_sftp(id);
        self.publish(EngineEvent::Session {
            connection: id,
            change: SessionChange::Closed,
        });
    }
}

#[cfg(test)]
#[path = "connection_routes_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "connection_routes_change_tests.rs"]
mod change_tests;
