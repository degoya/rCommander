//! The file-list tools: a panel's order, its view (full, brief, a column set, the comments),
//! hidden entries, the selection by mask (Num+, Num-) or extension, and opening an entry as Enter
//! does; and the columns the window shows beside the panels (RC-120-39).
//! `view_favorites_fold` and `view_favorites_move` fold and move the sections of the favorites column.

use rc_engine::{Command, FavoritesSection, InspectorSection, ListMode, SortKey};
use rmcp::{handler::server::wrapper::Parameters, schemars, tool, tool_router};
use serde::Deserialize;

use super::{panels::PanelArg, plugin_field};
use crate::{
    RcMcpServer,
    answer::{ToolResult, error_result},
};

#[derive(Debug, Clone, Copy, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum SortKeyArg {
    Name,
    Ext,
    Size,
    Date,
    Created,
    Accessed,
    Comment,
    Plugin,
}

impl SortKeyArg {
    /// The key where it needs nothing beside it; `None` for a plugin's field.
    fn own(self) -> Option<SortKey> {
        Some(match self {
            SortKeyArg::Name => SortKey::Name,
            SortKeyArg::Ext => SortKey::Ext,
            SortKeyArg::Size => SortKey::Size,
            SortKeyArg::Date => SortKey::Date,
            SortKeyArg::Created => SortKey::Created,
            SortKeyArg::Accessed => SortKey::Accessed,
            SortKeyArg::Comment => SortKey::Comment,
            SortKeyArg::Plugin => return None,
        })
    }
}

#[derive(Debug, Clone, Copy, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ModeArg {
    Full,
    Brief,
    /// A column set: `set` names it.
    Custom,
    /// Name, ext and the descript.ion comment.
    Comments,
    /// A grid of tiles: a picture's thumbnail or an icon over each name.
    Thumbnails,
}

/// A section of the favorites column.
#[derive(Debug, Clone, Copy, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum SectionArg {
    /// The standard folders.
    Favorites,
    /// Disks and devices.
    Devices,
    /// The saved servers and open connections.
    Connections,
    /// The network shares, by server.
    Shares,
}

impl From<SectionArg> for FavoritesSection {
    fn from(section: SectionArg) -> Self {
        match section {
            SectionArg::Favorites => Self::Favorites,
            SectionArg::Devices => Self::Devices,
            SectionArg::Connections => Self::Connections,
            SectionArg::Shares => Self::Shares,
        }
    }
}

/// What `panel_select` does.
#[derive(Debug, Clone, Copy, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum SelectAction {
    /// Select every entry, directories included.
    All,
    /// Deselect every entry.
    None,
    /// Select what is not selected and deselect the rest.
    Invert,
    /// Select every file with the extension of the file under the cursor.
    SelectExtension,
    /// Deselect every file with the extension of the file under the cursor.
    DeselectExtension,
    /// Select again what was selected before the last file operation.
    Restore,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct SortParams {
    /// `name`, `ext`, `size`, `date` (modified), `created`, `accessed`, `comment` or `plugin` (the
    /// content plugin's field `field`).
    pub key: SortKeyArg,
    /// The field for the key `plugin`, <prefix>.<field>[.<unit>] as image.width.px.
    #[serde(default)]
    pub field: Option<String>,
    /// Omitted: the panel's key again turns the direction around, another key starts largest
    /// and newest first for size and date, from A for name and ext, a plugin's field as its
    /// plugin says.
    #[serde(default)]
    pub descending: Option<bool>,
    /// `left` or `right`; the active panel when omitted.
    #[serde(default)]
    pub panel: Option<PanelArg>,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct SetViewParams {
    /// `full` (name, ext, size, date columns), `brief` (names only, several columns), `custom`
    /// (the column set `set`) or `comments` (name, ext, comment).
    pub mode: ModeArg,
    /// The column set's id from column_sets_list; required with `custom`.
    #[serde(default)]
    pub set: Option<i64>,
    /// `left` or `right`; the active panel when omitted.
    #[serde(default)]
    pub panel: Option<PanelArg>,
}

/// A section of the preview column's inspector.
#[derive(Debug, Clone, Copy, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum InspectorSectionArg {
    /// Name, kind, size, location and dates.
    General,
    /// Owner, group and mode, or the attribute flags.
    Permissions,
}

impl From<InspectorSectionArg> for InspectorSection {
    fn from(section: InspectorSectionArg) -> Self {
        match section {
            InspectorSectionArg::General => Self::General,
            InspectorSectionArg::Permissions => Self::Permissions,
        }
    }
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct InspectorFoldParams {
    /// `general` or `permissions`; omitted, every section.
    #[serde(default)]
    pub section: Option<InspectorSectionArg>,
    /// `true` folds the section, `false` unfolds it; omitted, it switches (every section: all
    /// fold unless all are folded already).
    #[serde(default)]
    pub folded: Option<bool>,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ShowTreeParams {
    /// `true` shows the folder tree, `false` the files again; omitted, it switches.
    #[serde(default)]
    pub show: Option<bool>,
    /// `left` or `right`; the active panel when omitted.
    #[serde(default)]
    pub panel: Option<PanelArg>,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ShowHiddenParams {
    /// `true` shows hidden and system entries, `false` hides them; omitted, it switches.
    #[serde(default)]
    pub show: Option<bool>,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ColumnParams {
    /// `true` shows the column, `false` hides it; omitted, it switches.
    #[serde(default)]
    pub shown: Option<bool>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct FavoritesFoldParams {
    /// `favorites`, `devices`, `connections` or `shares`.
    pub section: SectionArg,
    /// `true` folds the section, `false` unfolds it; omitted, it switches.
    #[serde(default)]
    pub folded: Option<bool>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct FavoritesMoveParams {
    /// `favorites`, `devices`, `connections` or `shares`.
    pub section: SectionArg,
    /// The section it is put before; omitted, it goes to the end.
    #[serde(default)]
    pub before: Option<SectionArg>,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct SelectParams {
    pub action: SelectAction,
    /// `left` or `right`; the active panel when omitted.
    #[serde(default)]
    pub panel: Option<PanelArg>,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct MaskParams {
    /// Masks: several separated by `;`, `*` and `?` as wildcards, masks after
    /// `|` excluded (`*.txt;*.md|draft*`). They match files only; a mask ending in `\` matches
    /// directories. Omitted: `*.*`, every file.
    #[serde(default)]
    pub mask: Option<String>,
    /// `left` or `right`; the active panel when omitted.
    #[serde(default)]
    pub panel: Option<PanelArg>,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct OpenParams {
    /// Absolute, or relative to the panel's directory; the entry under the cursor when omitted.
    #[serde(default)]
    pub path: Option<String>,
    /// `left` or `right`; the active panel when omitted.
    #[serde(default)]
    pub panel: Option<PanelArg>,
}

/// The command for `panel_select`.
fn select_command(params: SelectParams) -> Command {
    let panel = params.panel.map(Into::into);
    match params.action {
        SelectAction::All => Command::SelectAll { panel },
        SelectAction::None => Command::DeselectAll { panel },
        SelectAction::Invert => Command::InvertSelection { panel },
        SelectAction::SelectExtension | SelectAction::DeselectExtension => {
            Command::SelectExtension {
                panel,
                select: matches!(params.action, SelectAction::SelectExtension),
            }
        }
        SelectAction::Restore => Command::RestoreSelection { panel },
    }
}

#[tool_router(router = file_list_router, vis = "pub(crate)")]
impl RcMcpServer {
    #[tool(
        description = "Sort a panel's entries by name, ext, size, date (modified), created, accessed or comment (descript.ion; by name until the panel shows comments); directories stay on top - with the setting sort.folders_by_name on, always from A to Z among themselves - and names compare naturally (file2 before file10), ignoring case. Without descending the same key again turns the direction around. The cursor stays on its entry. key plugin with field (<prefix>.<field>[.<unit>], image.width.px) sorts by what a content plugin reads: every file of the folder is asked in the background, the state has sorting true until all have answered, and then list_dir of the panel's folder and the panel are in that order; files without a value come last, by name, whichever the direction, and so do files whose contents are protected - they are never read. Answers the panel's state with its sort (by, descending). Errors: plugin_field_unknown (names the fields there are), invalid_params (plugin without field, field without plugin)."
    )]
    pub(crate) async fn panel_sort(
        &self,
        Parameters(params): Parameters<SortParams>,
    ) -> ToolResult {
        let key = match (params.key.own(), params.field.as_deref()) {
            (Some(key), None) => key,
            (None, Some(name)) => match plugin_field::named(&self.context.engine, name).await {
                Ok(field) => SortKey::Plugin(field),
                Err(refused) => return Ok(refused),
            },
            _ => {
                return Ok(error_result(
                    "invalid_params",
                    "field names a content plugin's field and goes with key plugin, and only with it",
                ));
            }
        };
        self.run(Command::Sort {
            panel: params.panel.map(Into::into),
            key,
            descending: params.descending,
        })
        .await
    }

    #[tool(
        description = "Show a panel in the full view (name, ext, size, date columns), the brief view (names only, in several columns), a column set (custom, with set from column_sets_list), the comments view (name, ext, descript.ion comment) or the thumbnails (a grid of tiles, a picture's thumbnail or an icon over each name; the tiles are the window's, get_panel_state reads the same entries). Chosen this way the view stays until the panel enters a folder another column set's mask matches. Answers the panel's state. Errors: column_set_unknown, invalid_params (custom without set)."
    )]
    pub(crate) async fn panel_set_view(
        &self,
        Parameters(params): Parameters<SetViewParams>,
    ) -> ToolResult {
        let mode = match (params.mode, params.set) {
            (ModeArg::Full, _) => ListMode::Full,
            (ModeArg::Brief, _) => ListMode::Brief,
            (ModeArg::Comments, _) => ListMode::Comments,
            (ModeArg::Thumbnails, _) => ListMode::Thumbnails,
            (ModeArg::Custom, Some(set)) => ListMode::Custom { set },
            (ModeArg::Custom, None) => {
                return Ok(error_result(
                    "invalid_params",
                    "the custom view needs set: a column set's id from column_sets_list",
                ));
            }
        };
        self.run(Command::SetListMode {
            panel: params.panel.map(Into::into),
            mode,
        })
        .await
    }

    #[tool(
        description = "Show the folder tree of a panel's drive in the panel's place (Ctrl+F8), or its files again; omitted show switches. In the window the other panel follows the tree's cursor; the panel keeps its folder, so get_panel_state and list_dir read as before. Answers the panel's state with view tree or files."
    )]
    pub(crate) async fn panel_show_tree(
        &self,
        Parameters(params): Parameters<ShowTreeParams>,
    ) -> ToolResult {
        self.run(Command::ShowTree {
            panel: params.panel.map(Into::into),
            show: params.show,
        })
        .await
    }

    #[tool(
        description = "Show or hide hidden and system entries (dot files; the hidden or system attribute on Windows) in both panels; the choice is kept for the next start. list_dir always lists them, marked hidden. Answers the active panel's state."
    )]
    pub(crate) async fn panel_show_hidden(
        &self,
        Parameters(params): Parameters<ShowHiddenParams>,
    ) -> ToolResult {
        self.run(Command::ToggleHidden { show: params.show }).await
    }

    #[tool(
        description = "Change a panel's whole selection: all, none, invert, select_extension or deselect_extension (files with the extension of the file under the cursor), restore (the selection before the last file operation). Answers the panel's state with the selected names."
    )]
    pub(crate) async fn panel_select(
        &self,
        Parameters(params): Parameters<SelectParams>,
    ) -> ToolResult {
        self.run(select_command(params)).await
    }

    #[tool(
        description = "Select the files of a panel that a mask matches, as Num+ does: *.txt;*.doc, several masks separated by ;, masks after | excluded, a trailing backslash for directories (files only otherwise; with the setting selection.include_folders on, a mask without a trailing backslash matches directories by the same names too, never ..; the setting is the person's and this tool leaves it as it is). A mask ending in .* takes names without a dot too, as *.* does. Omitted mask: every file. Adds to the selection; answers the panel's state."
    )]
    pub(crate) async fn panel_select_by_mask(
        &self,
        Parameters(params): Parameters<MaskParams>,
    ) -> ToolResult {
        self.run(Command::SelectByMask(rc_engine::MaskRequest {
            panel: params.panel.map(Into::into),
            mask: params.mask,
        }))
        .await
    }

    #[tool(
        description = "Deselect the files of a panel that a mask matches, as Num- does; the same masks as panel_select_by_mask, directories included as there under selection.include_folders. Answers the panel's state."
    )]
    pub(crate) async fn panel_deselect_by_mask(
        &self,
        Parameters(params): Parameters<MaskParams>,
    ) -> ToolResult {
        self.run(Command::DeselectByMask(rc_engine::MaskRequest {
            panel: params.panel.map(Into::into),
            mask: params.mask,
        }))
        .await
    }

    #[tool(
        description = "Open an entry as Enter does in the window: a directory is shown in the panel; a file one of the person's internal associations takes (settings_get files.associations) runs that rule's open command; a program starts and any other file opens in the program the system associates with it. A file whose rule starts as administrator or asks for its parameters is the person's to open (gui_only). path is absolute or relative to the panel's directory; omitted, the entry under the cursor. A file on an SFTP or FTP server is fetched into a read-only local copy that nobody watches - nothing goes back to the server; one that would run as a program is refused (remote_edit_program). Without a path the question names the entry under the cursor, and that entry is opened even if the cursor moves before the person allows it. Errors: not_found, unsupported, open_failed, invalid_name, remote_edit_program, panel_changed (the panel shows another folder than the question did)."
    )]
    pub(crate) async fn file_open(&self, Parameters(params): Parameters<OpenParams>) -> ToolResult {
        self.run(Command::OpenFile {
            panel: params.panel.map(Into::into),
            path: params.path,
        })
        .await
    }

    #[tool(
        description = "Show or hide the window's favorites column for this session: the drive menu's entries (drives, devices, WSL, servers) left of the panels; omitted shown switches. Purely visual: drives_list reads the same entries, and a window too narrow for the panels beside it leaves the column out. The setting panels.favorites_column is the column at the next start. Answers the active panel's state."
    )]
    pub(crate) async fn view_favorites_column(
        &self,
        Parameters(params): Parameters<ColumnParams>,
    ) -> ToolResult {
        self.run(Command::ToggleFavoritesColumn {
            shown: params.shown,
        })
        .await
    }

    #[tool(
        description = "Show or hide the window's preview column for this session: Quick View right of the panels, following the active panel's cursor; omitted shown switches. Purely visual: files_read_text and files_read_hex read what it shows, and a window too narrow for the panels beside it leaves the column out. The setting panels.preview_column is the column at the next start. Answers the active panel's state."
    )]
    pub(crate) async fn view_preview_column(
        &self,
        Parameters(params): Parameters<ColumnParams>,
    ) -> ToolResult {
        self.run(Command::TogglePreviewColumn {
            shown: params.shown,
        })
        .await
    }

    #[tool(
        description = "Fold or unfold one section of the window's favorites column, as a click on its heading does: section is favorites, devices, connections or shares; folded true folds it, false unfolds it, omitted switches. Only while the setting panels.favorites_sections groups the column; otherwise it changes nothing. The fold is kept for the next start. Purely visual: drives_list reads the same entries. Answers the active panel's state."
    )]
    pub(crate) async fn view_favorites_fold(
        &self,
        Parameters(params): Parameters<FavoritesFoldParams>,
    ) -> ToolResult {
        self.run(Command::FavoritesFold {
            section: params.section.into(),
            folded: params.folded,
        })
        .await
    }

    #[tool(
        description = "Move one section of the window's favorites column before another, or to the end when before is omitted, as dragging its heading does: section and before are favorites, devices, connections or shares. Only while the setting panels.favorites_sections groups the column; otherwise it changes nothing. The order is kept for the next start. Purely visual: drives_list reads the same entries. Answers the active panel's state."
    )]
    pub(crate) async fn view_favorites_move(
        &self,
        Parameters(params): Parameters<FavoritesMoveParams>,
    ) -> ToolResult {
        self.run(Command::FavoritesMove {
            section: params.section.into(),
            before: params.before.map(Into::into),
        })
        .await
    }

    #[tool(
        description = "Show or hide the inspector under the preview column's Quick View for this session: the entry's name, kind, size, location, dates, owner and mode, from what the panel already lists; omitted shown switches. Purely visual: list_dir and files_stat read the same facts. It stands only in the preview column (view_preview_column). The setting panels.preview_inspector is the switch at the next start. Answers the active panel's state."
    )]
    pub(crate) async fn view_preview_inspector(
        &self,
        Parameters(params): Parameters<ColumnParams>,
    ) -> ToolResult {
        self.run(Command::TogglePreviewInspector {
            shown: params.shown,
        })
        .await
    }

    #[tool(
        description = "Fold or unfold a section of the inspector under the preview column's Quick View general (name, kind, size, location, dates) or permissions (owner, group, mode); omitted section means every one, omitted folded switches. Purely visual: list_dir and files_stat read the same facts. The inspector shows only while it is on (view_preview_inspector, or the setting panels.preview_inspector); the folds are kept for the next start. Answers the active panel's state."
    )]
    pub(crate) async fn view_fold_preview_inspector(
        &self,
        Parameters(params): Parameters<InspectorFoldParams>,
    ) -> ToolResult {
        self.run(Command::FoldPreviewInspector {
            section: params.section.map(Into::into),
            folded: params.folded,
        })
        .await
    }
}

#[cfg(test)]
#[path = "file_list_tests.rs"]
mod tests;
