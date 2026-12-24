//! `Engine::dispatch` for the `tabs` group (`registry/tabs.rs`).

/// The `tabs` group's arms, in the order of its rows (`dispatch/arms.rs`).
macro_rules! arms {
    ($next:ident, $state:tt, $self:ident, { $($done:tt)* }) => {
        $next! { $state, $self, { $($done)*
            Command::ListTabs(request) => Ok($self.list_tabs(request.panel)),
            Command::OpenTab(request) => on_heap(|| $self.open_tab(request)).await,
            Command::CloseTab(request) => on_heap(|| $self.close_tab(request)).await,
            Command::ReopenTab(request) => on_heap(|| $self.reopen_tab(request.panel)).await,
            Command::SelectTab(request) => {
                on_heap(|| $self.select_tab(request.panel, request.tab)).await
            }
            Command::NextTab(request) => on_heap(|| $self.next_tab(request)).await,
            Command::LockTab(request) => $self.lock_tab(request),
            Command::CopyTabToOther(request) => $self.copy_tab_to_other(request),
            Command::MoveTab(request) => $self.move_tab(request),
            Command::RenameTab { panel, tab, title } => {
                $self.rename_tab(panel, tab, title.as_deref())
            }
            Command::CloseAllTabs {
                panel,
                include_locked,
            } => Ok(on_heap(|| $self.close_all_tabs(panel, include_locked)).await),
            Command::SwapPanels(request) => Ok($self.swap_panels(request.with_tabs)),
            Command::TransferDir(request) => on_heap(|| $self.transfer_dir(request)).await,
        } }
    };
}
pub(crate) use arms;
