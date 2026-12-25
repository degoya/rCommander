//! Where each writing tool writes, and what of (RC-120-89): the table the question about a
//! server is judged by.
//!
//! [`PLACES`] names, per tool, the arguments that say where contents go. The gate resolves them
//! as the command does (`Engine::resolve_target`) and asks when the place lies on a server or a
//! device. Every other tool that is no `read` tool stands in `NOWHERE` with the reason why
//! nothing of this machine reaches a server through it unasked, or among the tools that save a
//! host (`tools::HOST_TOOLS`, `tools::IMPORT_TOOLS`). A new writing tool in none of them fails
//! `destinations_tests::every_writing_tool_says_where_it_writes`.

use rc_engine::PanelId;

/// The panel an argument is read against.
#[derive(Debug, Clone, Copy)]
pub(super) enum Side {
    /// The call's panel (`panel`, the active one when omitted).
    Own,
    /// The panel other than the call's.
    Other,
    Left,
    Right,
}

impl Side {
    /// The panel meant in a call on `panel`.
    pub(super) fn of(self, panel: PanelId) -> PanelId {
        match self {
            Self::Own => panel,
            Self::Other => panel.other(),
            Self::Left => PanelId::Left,
            Self::Right => PanelId::Right,
        }
    }
}

/// A place a tool writes contents to.
#[derive(Debug, Clone, Copy)]
pub(super) struct Place {
    /// The argument naming it. Omitted, it is the folder of the panel - or, with `from`, the
    /// folder of the file the contents come from.
    pub(super) argument: &'static str,
    pub(super) side: Side,
    /// Written to only when this argument has this value.
    pub(super) when: Option<(&'static str, &'static str)>,
    /// The one file whose contents go there, where an argument names it: on the same server
    /// they are there already, and nothing leaves this machine.
    pub(super) from: Option<(&'static str, Side)>,
}

const fn to(argument: &'static str, side: Side) -> Place {
    Place {
        argument,
        side,
        when: None,
        from: None,
    }
}

/// The tools that write contents to a place an argument or a panel names.
pub(super) const PLACES: &[(&str, &[Place])] = &[
    ("archives_add", &[to("target", Side::Other)]),
    ("archives_extract", &[to("target", Side::Other)]),
    ("archives_pack", &[to("target", Side::Other)]),
    (
        "dirs_sync_apply",
        &[to("left", Side::Left), to("right", Side::Right)],
    ),
    (
        "files_combine",
        &[Place {
            from: Some(("path", Side::Own)),
            ..to("target_dir", Side::Own)
        }],
    ),
    (
        "files_compare_apply",
        &[
            Place {
                when: Some(("direction", "left_to_right")),
                from: Some(("left", Side::Left)),
                ..to("right", Side::Right)
            },
            Place {
                when: Some(("direction", "right_to_left")),
                from: Some(("right", Side::Right)),
                ..to("left", Side::Left)
            },
        ],
    ),
    // The comment is the call's own text, so it asks wherever the file's server is.
    ("files_set_comment", &[to("path", Side::Own)]),
    (
        "files_split",
        &[Place {
            from: Some(("path", Side::Own)),
            ..to("target_dir", Side::Own)
        }],
    ),
    ("ops_copy", &[to("target", Side::Other)]),
    ("ops_move", &[to("target", Side::Other)]),
];

/// The tool that queues transfers saved before: it writes to the targets of the list it names.
/// Its files are read when it runs, so what was asked about when they were first queued is not
/// what goes now (RC-130-31).
pub(super) const SAVED_LIST: &str = "queue_load";

/// The places `tool` writes contents to; none for a tool that is not in [`PLACES`].
pub(super) fn places(tool: &str) -> &'static [Place] {
    PLACES
        .iter()
        .find(|(name, _)| *name == tool)
        .map(|(_, places)| *places)
        .unwrap_or_default()
}

/// The other tools that are no `read` tools, by the reason why they do not ask about a server
/// here.
#[cfg(test)]
pub(super) const NOWHERE: &[(&str, &[&str])] = &[
    (
        "changes names, times or marks of what is there already and sends no contents",
        &[
            "files_create_link",
            "files_set_attributes",
            "multi_rename_apply",
            "multi_rename_undo",
            "ops_mkdir",
        ],
    ),
    (
        "writes the checksums of files of a folder into that folder",
        &["files_checksum_create"],
    ),
    (
        "writes on this machine only",
        &["db_backup", "panel_selection_to_file"],
    ),
    (
        "takes away and sends nothing",
        &["archives_delete", "ops_delete"],
    ),
    (
        "steers transfers that were asked about, or a person's own, when they were queued",
        &[
            "ops_cancel",
            "ops_pause",
            "ops_resume",
            "queue_assign",
            "queue_assign_many",
            "queue_clear",
            "queue_clear_finished",
            "queue_create",
            "queue_delete",
            "queue_delete_saved",
            "queue_discard",
            "queue_move",
            "queue_move_many",
            "queue_pause",
            "queue_pause_all",
            "queue_remove",
            "queue_rename",
            "queue_resume_all",
            "queue_save",
            "queue_start",
        ],
    ),
    (
        "logs in to a saved server or ends a session, and sends no file",
        &[
            "connections_connect",
            "connections_disconnect",
            "connections_test",
            "forwards_delete",
            "forwards_stop",
            "forwards_stop_all",
        ],
    ),
    (
        "writes rCommander's own settings and lists and no address of a server",
        &[
            "column_sets_create",
            "column_sets_delete",
            "column_sets_move",
            "column_sets_rename",
            "column_sets_update",
            "connections_delete",
            "connections_folder_create",
            "connections_folder_delete",
            "connections_folder_move",
            "connections_folder_rename",
            "connections_move",
            "connections_set_favourite",
            "connections_set_folder_favourite",
            "connections_set_session_prefs",
            "credentials_delete",
            "credentials_move",
            "credentials_save",
            "diagnostics_clear_error_log",
            "diagnostics_set_retention",
            "filters_delete",
            "filters_rename",
            "filters_save",
            "hotlist_add",
            "hotlist_add_folder",
            "hotlist_delete",
            "hotlist_move",
            "hotlist_update",
            "login_scripts_delete",
            "multi_rename_preset_delete",
            "multi_rename_preset_rename",
            "multi_rename_preset_save",
            "proxies_delete",
            "searches_delete",
            "searches_save",
            "settings_set",
            "theme_select",
            "workspaces_capture",
            "workspaces_create",
            "workspaces_delete",
            "workspaces_move",
            "workspaces_rename",
            "workspaces_update",
        ],
    ),
    (
        "saves the hosts of an inventory whose address only a person sets, in the window",
        &["inventory_refresh"],
    ),
    (
        "is exec, or destructive, and so asks by its class",
        &[
            "button_bars_run",
            "drives_unmap_network",
            "file_open",
            "login_scripts_assign",
            "ssh_exec",
            "start_menu_run",
            "terminal_close",
            "terminal_open",
            "terminal_read_screen",
            "terminal_send_input",
            "user_commands_run",
            "workspaces_apply",
        ],
    ),
    (
        "is exec as soon as it brings a step",
        &["login_scripts_create", "login_scripts_update"],
    ),
];
