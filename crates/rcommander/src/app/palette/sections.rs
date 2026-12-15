//! The sections of the favorites column in the command palette: while `panels.favorites_sections`
//! groups the column, a row per section folds or unfolds it ("Fold or unfold section: Shares",
//! `view.favorites_fold`) and one moves it to the end ("Move section to the end: Shares",
//! `view.favorites_move`); a section before another is the heading's drag. `reach.json` names
//! both commands `listed`. The same goes for the inspector under the preview column
//! (`view.fold_preview_inspector`): while it is shown, a row per section folds or unfolds it.

use rc_engine::{Command, FavoritesSection, InspectorSection};

use super::{Action, Entry, sort_by_label};
use crate::i18n::t;

/// The commands whose palette rows the sections make.
#[cfg(test)]
pub const LISTED: &[&str] = &[
    "view.favorites_fold",
    "view.favorites_move",
    "view.fold_preview_inspector",
];

/// Each section with the name its rows have.
const SECTIONS: [(FavoritesSection, &str); 4] = [
    (FavoritesSection::Favorites, "favorites"),
    (FavoritesSection::Devices, "devices"),
    (FavoritesSection::Connections, "connections"),
    (FavoritesSection::Shares, "shares"),
];

/// The words the column's heading of `section` has.
fn title(section: FavoritesSection) -> &'static str {
    match section {
        FavoritesSection::Favorites => t!("drives.group_favorites"),
        FavoritesSection::Devices => t!("drives.section_devices"),
        FavoritesSection::Connections => t!("drives.section_connections"),
        FavoritesSection::Shares => t!("drives.section_shares"),
    }
}

/// The rows of the sections among `entries`, all sorted by label again; none while the column is
/// not in `sections`.
pub fn add_rows(entries: &mut Vec<Entry>, sections: bool) {
    if !sections {
        return;
    }
    for (section, id) in SECTIONS {
        let name = title(section);
        let fold = Command::FavoritesFold {
            section,
            folded: None,
        };
        let to_end = Command::FavoritesMove {
            section,
            before: None,
        };
        let rows = [
            (
                format!("favorites_fold:{id}"),
                t!("palette.favorites_fold", name = name),
                fold,
            ),
            (
                format!("favorites_move_end:{id}"),
                t!("palette.favorites_move_end", name = name),
                to_end,
            ),
        ];
        entries.extend(rows.map(|(name, label, command)| Entry {
            name,
            label,
            keys: String::new(),
            chords: String::new(),
            action: Action::Run(Box::new(command)),
            current: false,
        }));
    }
    sort_by_label(entries);
}

/// The rows of the inspector's sections among `entries`, all sorted by label again; none while
/// the inspector is not `shown`.
pub fn add_inspector_rows(entries: &mut Vec<Entry>, shown: bool) {
    if !shown {
        return;
    }
    let sections = [
        (
            InspectorSection::General,
            "general",
            t!("inspector.general"),
        ),
        (
            InspectorSection::Permissions,
            "permissions",
            t!("inspector.permissions"),
        ),
    ];
    entries.extend(sections.map(|(section, id, name)| Entry {
        name: format!("inspector_fold:{id}"),
        label: t!("palette.inspector_fold", name = name),
        keys: String::new(),
        chords: String::new(),
        action: Action::Run(Box::new(Command::FoldPreviewInspector {
            section: Some(section),
            folded: None,
        })),
        current: false,
    }));
    sort_by_label(entries);
}

#[cfg(test)]
#[path = "sections_tests.rs"]
mod tests;
