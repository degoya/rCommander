//! `Engine::dispatch` for the `history` group (`registry/history.rs`).

/// The `history` group's arms, in the order of its rows (`dispatch/arms.rs`).
macro_rules! arms {
    ($next:ident, $state:tt, $self:ident, { $($done:tt)* }) => {
        $next! { $state, $self, { $($done)*
            Command::HistoryBack(request) => {
                on_heap(|| $self.history_step(request.panel, -1)).await
            }
            Command::HistoryForward(request) => {
                on_heap(|| $self.history_step(request.panel, 1)).await
            }
            Command::HistoryList(request) => Ok($self.history_list(request.panel)),
            Command::HistoryJump(request) => on_heap(|| $self.history_jump(request)).await,
            Command::HistoryOpenFrequent { panel, index } => {
                on_heap(|| $self.history_open_frequent(panel, index)).await
            }
        } }
    };
}
pub(crate) use arms;
