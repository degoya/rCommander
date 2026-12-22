//! `Engine::dispatch` for the `multi_rename` group (`registry/multi_rename.rs`).

/// The `multi_rename` group's arms, in the order of its rows (`dispatch/arms.rs`).
macro_rules! arms {
    ($next:ident, $state:tt, $self:ident, { $($done:tt)* }) => {
        $next! { $state, $self, { $($done)*
            Command::MultiRenameApply(request) => {
                on_heap(|| $self.multi_rename_apply(&request)).await
            }
            Command::MultiRenameNextStep { names } => {
                on_heap(|| $self.multi_rename_next_step(names)).await
            }
            Command::MultiRenameOpenDialog { panel } => Ok($self.multi_rename_dialog(panel)),
            Command::MultiRenamePresetDelete { name } => {
                on_heap(|| $self.delete_rename_preset(&name)).await
            }
            Command::MultiRenamePresetList => on_heap(|| $self.rename_presets()).await,
            Command::MultiRenamePresetRename { name, new_name } => {
                on_heap(|| $self.rename_rename_preset(&name, &new_name)).await
            }
            Command::MultiRenamePresetSave { name, rule } => {
                on_heap(|| $self.save_rename_preset(&name, &rule)).await
            }
            Command::MultiRenamePreview(request) => {
                on_heap(|| $self.multi_rename_preview(&request)).await
            }
            Command::MultiRenameUndo => on_heap(|| $self.multi_rename_undo()).await,
        } }
    };
}
pub(crate) use arms;
