//! `Engine::dispatch` for the `settings` group (`registry/settings.rs`).

/// The `settings` group's arms, in the order of its rows (`dispatch/arms.rs`).
macro_rules! arms {
    ($next:ident, $state:tt, $self:ident, { $($done:tt)* }) => {
        $next! { $state, $self, { $($done)*
            Command::ListKeymap => on_heap(|| $self.list_keymap()).await,
            Command::SetKeymap { overrides } => on_heap(|| $self.set_keymap(&overrides)).await,
            Command::GetSettings { key } => on_heap(|| $self.get_settings(key.as_deref())).await,
            Command::SetSetting { key, value } => on_heap(|| $self.set_setting(&key, &value)).await,
        } }
    };
}
pub(crate) use arms;
