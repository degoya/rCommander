//! `Engine::dispatch` for the `hostkeys` group (`registry/hostkeys.rs`).

/// The `hostkeys` group's arms, in the order of its rows (`dispatch/arms.rs`).
macro_rules! arms {
    ($next:ident, $state:tt, $self:ident, { $($done:tt)* }) => {
        $next! { $state, $self, { $($done)*
            Command::AnswerHostKey { question, answer } => {
                on_heap(|| $self.answer_host_key(question, answer)).await
            }
            Command::ImportKnownHosts { path } => {
                on_heap(|| $self.import_host_keys(path.as_deref())).await
            }
            Command::ListHostKeys { filter } => {
                on_heap(|| $self.list_host_keys(filter.as_deref())).await
            }
            Command::ListRevokedHostKeys { filter } => {
                on_heap(|| $self.list_revoked_host_keys(filter.as_deref())).await
            }
            Command::RemoveHostKey { id } => on_heap(|| $self.remove_host_key(id)).await,
            Command::RemoveRevokedHostKey { id } => {
                on_heap(|| $self.remove_revoked_host_key(id)).await
            }
            Command::ReplaceHostKey { question } => {
                on_heap(|| $self.replace_host_key(question)).await
            }
        } }
    };
}
pub(crate) use arms;
