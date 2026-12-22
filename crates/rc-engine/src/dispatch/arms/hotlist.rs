//! `Engine::dispatch` for the `hotlist` group (`registry/hotlist.rs`).

/// The `hotlist` group's arms, in the order of its rows (`dispatch/arms.rs`).
macro_rules! arms {
    ($next:ident, $state:tt, $self:ident, { $($done:tt)* }) => {
        $next! { $state, $self, { $($done)*
            Command::ListHotlist {} => on_heap(|| $self.list_hotlist()).await,
            Command::AddHotlist(request) => on_heap(|| $self.add_hotlist(request)).await,
            Command::AddHotlistFolder(request) => {
                on_heap(|| $self.add_hotlist_folder(request)).await
            }
            Command::UpdateHotlist(request) => on_heap(|| $self.update_hotlist(request)).await,
            Command::MoveHotlist(request) => on_heap(|| $self.move_hotlist(request)).await,
            Command::DeleteHotlist { id } => on_heap(|| $self.delete_hotlist(id)).await,
            Command::OpenHotlist(request) => on_heap(|| $self.open_hotlist(request)).await,
        } }
    };
}
pub(crate) use arms;
