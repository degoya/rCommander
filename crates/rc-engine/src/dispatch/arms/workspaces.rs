//! `Engine::dispatch` for the `workspaces` group (`registry/workspaces.rs`).

/// The `workspaces` group's arms, in the order of its rows (`dispatch/arms.rs`).
macro_rules! arms {
    ($next:ident, $state:tt, $self:ident, { $($done:tt)* }) => {
        $next! { $state, $self, { $($done)*
            Command::ApplyWorkspace { id } => on_heap(|| $self.apply_workspace(id)).await,
            Command::CaptureWorkspace { id, name } => {
                on_heap(|| $self.capture_workspace(id, name)).await
            }
            Command::CreateWorkspace(request) => on_heap(|| $self.create_workspace(request)).await,
            Command::DeleteWorkspace { id } => on_heap(|| $self.delete_workspace(id)).await,
            Command::GetWorkspace { id } => on_heap(|| $self.get_workspace(id)).await,
            Command::ListWorkspaces {} => on_heap(|| $self.list_workspaces()).await,
            Command::WorkspaceManager {} => Ok($self.workspace_manager()),
            Command::MoveWorkspace { id, position } => {
                on_heap(|| $self.move_workspace(id, position)).await
            }
            Command::RenameWorkspace { id, name } => {
                on_heap(|| $self.rename_workspace(id, name)).await
            }
            Command::UpdateWorkspace(request) => on_heap(|| $self.update_workspace(request)).await,
        } }
    };
}
pub(crate) use arms;
