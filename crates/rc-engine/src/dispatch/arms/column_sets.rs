//! `Engine::dispatch` for the `column_sets` group (`registry/column_sets.rs`).

/// The `column_sets` group's arms, in the order of its rows (`dispatch/arms.rs`).
macro_rules! arms {
    ($next:ident, $state:tt, $self:ident, { $($done:tt)* }) => {
        $next! { $state, $self, { $($done)*
            Command::CreateColumnSet { name, spec } => {
                on_heap(|| $self.create_column_set(&name, &spec)).await
            }
            Command::DeleteColumnSet { id } => on_heap(|| $self.delete_column_set(id)).await,
            Command::GetColumnSet { id } => on_heap(|| $self.get_column_set(id)).await,
            Command::ListColumnSets {} => on_heap(|| $self.list_column_sets()).await,
            Command::MoveColumnSet { id, position } => {
                on_heap(|| $self.move_column_set(id, position)).await
            }
            Command::RenameColumnSet { id, name } => {
                on_heap(|| $self.update_column_set(id, Some(&name), None)).await
            }
            Command::UpdateColumnSet { id, spec } => {
                on_heap(|| $self.update_column_set(id, None, Some(&spec))).await
            }
        } }
    };
}
pub(crate) use arms;
