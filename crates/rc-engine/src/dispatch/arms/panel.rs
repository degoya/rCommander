//! `Engine::dispatch` for the `panel` group (`registry/panel.rs`).

/// The `panel` group's arms, in the order of its rows (`dispatch/arms.rs`).
macro_rules! arms {
    ($next:ident, $state:tt, $self:ident, { $($done:tt)* }) => {
        $next! { $state, $self, { $($done)*
            Command::GetPanelState { panel } => Ok(Outcome::Panel($self.panel_state(panel))),
            Command::GitStatus { panel } => Ok($self.git_status(panel)),
            Command::ListDir { panel, path } => {
                on_heap(|| $self.list_dir(panel, path.as_deref())).await
            }
            Command::Navigate { panel, path } => on_heap(|| $self.navigate(panel, &path)).await,
            Command::SetCursor { panel, target } => $self.set_cursor(panel, target),
            Command::SwitchActivePanel { panel } => Ok($self.switch_active(panel)),
            Command::ToggleSelection { panel, names } => $self.toggle_selection(panel, &names),
            Command::MoveCursor { panel, step } => Ok($self.move_cursor(panel, step)),
            Command::OpenEntry { panel } => on_heap(|| $self.open_entry(panel)).await,
            Command::ToggleCursorSelection { panel } => Ok($self.toggle_cursor_selection(panel)),
            Command::ToggleTerminal { panel } => on_heap(|| $self.toggle_terminal(panel)).await,
            Command::PanelRootFiles {
                panel,
                root,
                folder,
                remember,
            } => {
                on_heap(|| $self.panel_root_files(panel, root, folder.as_deref(), remember)).await
            }
            Command::Refresh { panel } => on_heap(|| $self.refresh_command(panel)).await,
            Command::Reread { panel } => on_heap(|| $self.reread(panel)).await,
            Command::LeaveDrive { panel } => on_heap(|| $self.leave_drive(panel)).await,
            Command::SelectAll { panel } => Ok($self.select_all(panel)),
            Command::DeselectAll { panel } => Ok($self.deselect_all(panel)),
            Command::InvertSelection { panel } => Ok($self.invert_selection(panel)),
            Command::Sort {
                panel,
                key,
                descending,
            } => on_heap(|| $self.sort(panel, key, descending)).await,
            Command::SetListMode { panel, mode } => {
                on_heap(|| $self.set_list_mode(panel, mode)).await
            }
            Command::ToggleComments { panel } => on_heap(|| $self.toggle_comments(panel)).await,
            Command::ToggleAutoColumns {} => on_heap(|| $self.toggle_auto_columns()).await,
            Command::ToggleWatch {} => on_heap(|| $self.toggle_watch()).await,
            Command::ToggleHidden { show } => on_heap(|| $self.toggle_hidden(show)).await,
            Command::SelectByMask(crate::MaskRequest { panel, mask }) => {
                Ok(on_heap(|| $self.select_by_mask(panel, mask.as_deref(), true)).await)
            }
            Command::DeselectByMask(crate::MaskRequest { panel, mask }) => {
                Ok(on_heap(|| $self.select_by_mask(panel, mask.as_deref(), false)).await)
            }
            Command::SelectExtension { panel, select } => Ok($self.select_extension(panel, select)),
            Command::RestoreSelection { panel } => Ok($self.restore_selection(panel)),
            Command::SelectRange { panel, step } => Ok($self.select_range(panel, step)),
            Command::CancelIo { panel } => Ok($self.cancel_io(panel)),
            Command::ChangeDrive { panel, drive } => {
                on_heap(|| $self.change_drive(panel, &drive)).await
            }
            Command::DriveMenu { panel } => Ok($self.drive_menu(panel)),
            Command::ShowFiles { panel } => on_heap(|| $self.show_files(panel)).await,
            Command::OpenTerminalHere { panel, other } => {
                on_heap(|| $self.open_terminal_here(panel, other)).await
            }
            Command::ContextMenu { panel } => Ok($self.context_menu(panel)),
            Command::ShowTree { panel, show } => Ok($self.show_tree(panel, show)),
            Command::CycleSeparateTree {} => on_heap(|| $self.cycle_separate_tree()).await,
            Command::ThumbnailZoom { step } => on_heap(|| $self.thumbnail_zoom(step)).await,
        } }
    };
}
pub(crate) use arms;
