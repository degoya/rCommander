//! A file's contents as the viewer reads them (RC-020-07), and the columns beside the panels
//! (RC-120-39).

use super::{CommandClass, CommandSpec};

/// This group's rows, sorted by id.
pub(super) const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        id: "files.read_hex",
        class: CommandClass::Read,
        summary: "A capped window of a file as hex rows, as xxd prints them; private keys withheld",
    },
    CommandSpec {
        id: "files.read_text",
        class: CommandClass::Read,
        summary: "A capped window of a file as text in its detected encoding, and whether it was cut",
    },
    CommandSpec {
        id: "panel.toggle_quick_view",
        class: CommandClass::Read,
        summary: "Show the file under a panel's cursor in the other panel (Quick View), or stop",
    },
    CommandSpec {
        id: "view.favorites_fold",
        class: CommandClass::Read,
        summary: "Fold, unfold or turn over one section of the favorites column in sections, kept for the next start",
    },
    CommandSpec {
        id: "view.favorites_move",
        class: CommandClass::Read,
        summary: "Move one section of the favorites column in sections before another, or to the end",
    },
    CommandSpec {
        id: "view.fold_preview_inspector",
        class: CommandClass::Read,
        summary: "Fold or unfold a section of the inspector under the preview column's Quick View, kept for the next start",
    },
    CommandSpec {
        id: "view.open",
        class: CommandClass::Read,
        summary: "Open a file in the window's viewer (Lister): text, binary, hex or image",
    },
    CommandSpec {
        id: "view.toggle_favorites_column",
        class: CommandClass::Read,
        summary: "Show or hide the column of drives, devices, WSL and servers left of the panels for this session",
    },
    CommandSpec {
        id: "view.toggle_preview_column",
        class: CommandClass::Read,
        summary: "Show or hide the Quick View column right of the panels, following the active panel, for this session",
    },
    CommandSpec {
        id: "view.toggle_preview_inspector",
        class: CommandClass::Read,
        summary: "Show or hide the inspector under the preview column's Quick View for this session",
    },
];

/// This group's [`super::Command`] variants, each after its id: `command.rs` gathers the
/// groups' lists into the enum, its serde names and [`super::Command::id`].
macro_rules! commands {
    ($next:ident, $rest:tt, { $($done:tt)* }) => {
        $next! { $rest, { $($done)*
            "files.read_hex" => ReadHex(ReadHexRequest),
            "files.read_text" => ReadText(ReadTextRequest),
            /// F3: the window's viewer (Lister) shows the file; announced as
            /// [`crate::EngineEvent::ViewFile`].
            "view.open" => ViewFile {
                #[serde(default)]
                panel: Option<PanelId>,
                /// Absolute, relative to the panel's directory, or a server's location
                /// (`sftp://`, `ftp://`); `None` is the entry under the cursor.
                #[serde(default)]
                path: Option<String>,
            },
            /// Ctrl+Q: the other panel shows the file under this panel's cursor, or its own view
            /// again; announced as [`crate::EngineEvent::QuickView`].
            "panel.toggle_quick_view" => ToggleQuickView {
                #[serde(default)]
                panel: Option<PanelId>,
            },
            /// A section of the favorites column in sections folded, unfolded (`folded`; `None`
            /// turns it over) and kept, as a click on its heading does; announced as
            /// [`crate::EngineEvent::FavoritesFold`].
            "view.favorites_fold" => FavoritesFold {
                section: crate::FavoritesSection,
                #[serde(default)]
                folded: Option<bool>,
            },
            /// A section of the favorites column in sections moved before `before`, or to the end
            /// (`None`), and kept, as a drag of its heading does; announced as
            /// [`crate::EngineEvent::FavoritesMove`].
            "view.favorites_move" => FavoritesMove {
                section: crate::FavoritesSection,
                #[serde(default)]
                before: Option<crate::FavoritesSection>,
            },
            /// The drive menu's entries as a column left of the panels, shown or hidden for the
            /// session (`shown`; `None` turns it over); announced as
            /// [`crate::EngineEvent::DockColumn`] (RC-120-39).
            "view.toggle_favorites_column" => ToggleFavoritesColumn {
                #[serde(default)]
                shown: Option<bool>,
            },
            /// Quick View docked in a column right of the panels, shown or hidden for the session
            /// (`shown`; `None` turns it over); announced as [`crate::EngineEvent::DockColumn`]
            /// (RC-120-39).
            "view.toggle_preview_column" => TogglePreviewColumn {
                #[serde(default)]
                shown: Option<bool>,
            },
            /// The inspector under the preview column's Quick View, shown or hidden for the
            /// session (`shown`; `None` turns it over); announced as
            /// [`crate::EngineEvent::DockColumn`].
            "view.toggle_preview_inspector" => TogglePreviewInspector {
                #[serde(default)]
                shown: Option<bool>,
            },
            /// A section of the inspector under the preview column's Quick View, folded or
            /// unfolded (`folded`; `None` turns it over), kept for the next start; no `section`
            /// is every one. Announced as [`crate::EngineEvent::FoldInspector`].
            "view.fold_preview_inspector" => FoldPreviewInspector {
                #[serde(default)]
                section: Option<crate::InspectorSection>,
                #[serde(default)]
                folded: Option<bool>,
            },
        } }
    };
}
pub(super) use commands;

#[cfg(test)]
#[path = "viewer_tests.rs"]
mod tests;
