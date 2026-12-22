//! `Engine::dispatch` for the `viewer` group (`registry/viewer.rs`).

/// The `viewer` group's arms, in the order of its rows (`dispatch/arms.rs`).
macro_rules! arms {
    ($next:ident, $state:tt, $self:ident, { $($done:tt)* }) => {
        $next! { $state, $self, { $($done)*
            Command::ReadHex(request) => on_heap(|| $self.read_hex(request)).await,
            Command::ReadText(request) => on_heap(|| $self.read_text(request)).await,
            Command::ViewFile { panel, path } => {
                on_heap(|| $self.view_file(panel, path.as_deref())).await
            }
            Command::ToggleQuickView { panel } => Ok($self.toggle_quick_view(panel)),
            Command::FavoritesFold { section, folded } => {
                Ok($self.fold_favorites_section(section, folded))
            }
            Command::FavoritesMove { section, before } => {
                Ok($self.move_favorites_section(section, before))
            }
            Command::ToggleFavoritesColumn { shown } => {
                Ok($self.toggle_dock_column(crate::DockColumn::Favorites, shown))
            }
            Command::TogglePreviewColumn { shown } => {
                Ok($self.toggle_dock_column(crate::DockColumn::Preview, shown))
            }
            Command::TogglePreviewInspector { shown } => {
                Ok($self.toggle_dock_column(crate::DockColumn::Inspector, shown))
            }
            Command::FoldPreviewInspector { section, folded } => {
                Ok($self.fold_inspector(section, folded))
            }
        } }
    };
}
pub(crate) use arms;
