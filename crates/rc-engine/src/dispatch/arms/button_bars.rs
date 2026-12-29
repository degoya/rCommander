//! `Engine::dispatch` for the `button_bars` group (`registry/button_bars.rs`).

/// The `button_bars` group's arms, in the order of its rows (`dispatch/arms.rs`).
macro_rules! arms {
    ($next:ident, $state:tt, $self:ident, { $($done:tt)* }) => {
        $next! { $state, $self, { $($done)*
            Command::DeleteButtonBar { id } => on_heap(|| $self.delete_button_bar(id)).await,
            Command::FocusButtonBar { bar } => Ok($self.focus_button_bar(bar)),
            Command::GetButtonBar { id } => on_heap(|| $self.get_button_bar(id)).await,
            Command::ImportButtonBar { path } => on_heap(|| $self.import_button_bar(&path)).await,
            Command::PreviewButtonBarImport { path } => {
                on_heap(|| $self.preview_button_bar_import(&path)).await
            }
            Command::ListButtonBars {} => on_heap(|| $self.list_button_bars()).await,
            Command::ButtonBarManager {} => Ok($self.button_bar_window()),
            Command::RenameButtonBar { id, name } => {
                on_heap(|| $self.rename_button_bar(id, &name)).await
            }
            Command::RunButton {
                bar,
                button,
                panel,
                params,
                files,
            } => on_heap(|| $self.run_button(bar, button, panel, params, files)).await,
            Command::SaveButtonBar { id, name, spec } => {
                on_heap(|| $self.save_button_bar(id, &name, &spec)).await
            }
            Command::ToggleBar { bar } => on_heap(|| $self.toggle_bar(bar)).await,
            Command::ToggleButtonBar {} => {
                on_heap(|| $self.toggle_bar(crate::BarKind::ButtonBar)).await
            }
            Command::ToggleEasyView {} => on_heap(|| $self.toggle_easy_view()).await,
            Command::ToggleVerticalButtonBar {} => {
                on_heap(|| $self.toggle_bar(crate::BarKind::VerticalButtonBar)).await
            }
        } }
    };
}
pub(crate) use arms;
