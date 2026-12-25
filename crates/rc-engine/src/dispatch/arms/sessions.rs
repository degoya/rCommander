//! `Engine::dispatch` for the `sessions` group (`registry/sessions.rs`).

/// The `sessions` group's arms, in the order of its rows (`dispatch/arms.rs`).
macro_rules! arms {
    ($next:ident, $state:tt, $self:ident, { $($done:tt)* }) => {
        $next! { $state, $self, { $($done)*
            Command::ConnectSession { id } => {
                on_heap(|| $self.connect_session(id, !from_mcp())).await
            }
            Command::DisconnectSession { id } => on_heap(|| $self.disconnect_session(id)).await,
            Command::TestConnection { id } => on_heap(|| $self.test_session(id, !from_mcp())).await,
            Command::KeySetup { id } => on_heap(|| $self.key_setup(id)).await,
            Command::KeySetupAnswer { question, accept } => {
                on_heap(|| $self.key_setup_answer(question, accept)).await
            }
            Command::GetRootFiles { id } => on_heap(|| $self.get_root_files(id)).await,
            Command::SetRootFiles { id, files } => {
                on_heap(|| $self.set_root_files(id, files)).await
            }
            Command::GetSessionPrefs { id } => on_heap(|| $self.get_session_prefs(id)).await,
            Command::SetSessionPrefs { id, prefs } => {
                on_heap(|| $self.set_session_prefs(id, &prefs)).await
            }
        } }
    };
}
pub(crate) use arms;
