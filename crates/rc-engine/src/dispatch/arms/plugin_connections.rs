//! `Engine::dispatch` for the `plugin_connections` group (`registry/plugin_connections.rs`,
//! RC-130-09).

/// The `plugin_connections` group's arms, in the order of its rows (`dispatch/arms.rs`).
macro_rules! arms {
    ($next:ident, $state:tt, $self:ident, { $($done:tt)* }) => {
        $next! { $state, $self, { $($done)*
            Command::DeletePluginConnection { connection } => {
                on_heap(|| $self.delete_plugin_connection(connection)).await
            }
            Command::ListPluginConnections {} => on_heap(|| $self.list_plugin_connections()).await,
            Command::PlacePluginConnection(place) => {
                on_heap(|| $self.place_plugin_connection(place)).await
            }
            Command::SavePluginConnection(request) => {
                on_heap(|| $self.save_plugin_connection(request)).await
            }
        } }
    };
}
pub(crate) use arms;
