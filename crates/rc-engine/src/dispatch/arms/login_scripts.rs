//! `Engine::dispatch` for the `login_scripts` group (`registry/login_scripts.rs`).

/// The `login_scripts` group's arms, in the order of its rows (`dispatch/arms.rs`).
macro_rules! arms {
    ($next:ident, $state:tt, $self:ident, { $($done:tt)* }) => {
        $next! { $state, $self, { $($done)*
            Command::ListLoginScripts => on_heap(|| $self.list_login_scripts()).await,
            Command::GetLoginScript { id } => on_heap(|| $self.get_login_script(id)).await,
            Command::CreateLoginScript { script } => {
                on_heap(|| $self.create_login_script(&script)).await
            }
            Command::UpdateLoginScript { id, patch } => {
                on_heap(|| $self.update_login_script(id, &patch)).await
            }
            Command::DeleteLoginScript { id } => on_heap(|| $self.delete_login_script(id)).await,
            Command::AssignLoginScript {
                connection_id,
                script_id,
            } => on_heap(|| $self.assign_login_script(connection_id, script_id)).await,
            Command::SetLoginScriptSecret {
                script_id,
                label,
                value,
            } => {
                on_heap(|| $self.set_login_script_secret(script_id, &label, &value)).await
            }
            Command::ClearLoginScriptSecret {
                script_id,
                secret_id,
            } => on_heap(|| $self.clear_login_script_secret(script_id, secret_id)).await,
        } }
    };
}
pub(crate) use arms;
