//! `Engine::dispatch` for the `connections` group (`registry/connections.rs`).

/// The `connections` group's arms, in the order of its rows (`dispatch/arms.rs`).
macro_rules! arms {
    ($next:ident, $state:tt, $self:ident, { $($done:tt)* }) => {
        $next! { $state, $self, { $($done)*
            Command::ListConnections => on_heap(|| $self.list_connections()).await,
            Command::GetConnection { id } => on_heap(|| $self.get_connection(id)).await,
            Command::CreateConnection {
                folder_id,
                connection,
            } => on_heap(|| $self.create_connection(folder_id, &connection)).await,
            Command::SaveConnection(request) => on_heap(|| $self.save_connection(&request)).await,
            Command::UpdateConnection { id, patch } => {
                on_heap(|| $self.update_connection(id, &patch)).await
            }
            Command::MoveConnection(crate::MoveConnectionRequest {
                id,
                folder_id,
                sort_order,
            }) => on_heap(|| $self.move_connection(id, folder_id, sort_order)).await,
            Command::DeleteConnection { id } => on_heap(|| $self.delete_connection(id)).await,
            Command::DuplicateConnection { id } => on_heap(|| $self.duplicate_connection(id)).await,
            Command::CreateFolder { parent_id, name } => {
                on_heap(|| $self.create_folder(parent_id, &name)).await
            }
            Command::RenameFolder { id, name } => on_heap(|| $self.rename_folder(id, &name)).await,
            Command::MoveFolder(crate::MoveFolderRequest {
                id,
                parent_id,
                sort_order,
            }) => on_heap(|| $self.move_folder(id, parent_id, sort_order)).await,
            Command::DeleteFolder { id, recursive } => {
                on_heap(|| $self.delete_folder(id, recursive)).await
            }
            Command::SaveCredential(request) => on_heap(|| $self.save_credential(&request)).await,
            Command::MoveCredential { id, folder_id } => {
                on_heap(|| $self.move_credential(id, folder_id)).await
            }
            Command::DeleteCredential { id } => on_heap(|| $self.delete_credential(id)).await,
            Command::SaveProxy(request) => on_heap(|| $self.save_proxy(&request)).await,
            Command::DeleteProxy { id } => on_heap(|| $self.delete_proxy(id)).await,
        } }
    };
}
pub(crate) use arms;
