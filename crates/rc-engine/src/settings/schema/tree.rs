//! The folder trees (RC-100-88): the separate tree beside the panels and its width on the
//! Appearance page, as Total Commander's `SeparateTree` and `SeparateTreeWidth`, and when a panel
//! follows a tree's cursor on the Folders page, as its "Tree: Press ENTER to open Dir in other
//! window". None is protected: `panel.cycle_separate_tree` writes the first. Beside them the
//! columns of RC-120-39: the drive menu's entries left of the panels and Quick View right of
//! them, each shown at the start while its switch is on. The favorites column can also list the
//! standard folders (`panels.favorites_places`) and group its entries in sections
//! (`panels.favorites_sections`).

use super::{Choice, SettingKind, SettingPage, SettingSpec};

/// Whether a tree stands beside the panels: `off`, `one` for both, `two`, one beside each.
pub const SEPARATE_TREE_KEY: &str = "panels.separate_tree";
/// The separate tree's width, in pixels at the default list font size; one for both trees.
pub const TREE_WIDTH_KEY: &str = "panels.tree_width";
/// Whether the drive menu's entries stand as a column left of the panels at the start.
pub const FAVORITES_COLUMN_KEY: &str = "panels.favorites_column";
/// Whether the favorites column lists the standard folders above the drives, and the drive menu
/// (Alt+F1, Alt+F2) too.
pub const FAVORITES_PLACES_KEY: &str = "panels.favorites_places";
/// Whether the favorites column groups its entries as Favorites, Devices, Connections and Shares
/// under plain names.
pub const FAVORITES_SECTIONS_KEY: &str = "panels.favorites_sections";
/// Whether Quick View stands in a column right of the panels at the start, following the active
/// panel.
pub const PREVIEW_COLUMN_KEY: &str = "panels.preview_column";
/// Whether the preview column shows the inspector - the entry's General and Permissions
/// sections - under the preview.
pub const PREVIEW_INSPECTOR_KEY: &str = "panels.preview_inspector";
/// Whether a panel shows the folder under a tree's cursor only after Enter, not after a pause.
pub const TREE_OPEN_ON_ENTER_KEY: &str = "tree.open_on_enter";

const SEPARATE_TREES: &[Choice] = &[
    Choice {
        value: "off",
        label: "setting.panels.separate_tree.off",
    },
    Choice {
        value: "one",
        label: "setting.panels.separate_tree.one",
    },
    Choice {
        value: "two",
        label: "setting.panels.separate_tree.two",
    },
];

/// Off by default, as in Total Commander.
pub(super) const SEPARATE_TREE: SettingSpec = SettingSpec {
    key: SEPARATE_TREE_KEY,
    page: SettingPage::Appearance,
    kind: SettingKind::Choice {
        choices: SEPARATE_TREES,
        default: "off",
    },
    label: "setting.panels.separate_tree",
    help: "setting.panels.separate_tree.help",
    protected: false,
    restart: false,
};

/// Dragged at the tree's edge as the divider is (RC-010-20).
pub(super) const TREE_WIDTH: SettingSpec = SettingSpec {
    key: TREE_WIDTH_KEY,
    page: SettingPage::Appearance,
    kind: SettingKind::Int {
        min: 120,
        max: 800,
        default: 220,
    },
    label: "setting.panels.tree_width",
    help: "setting.panels.tree_width.help",
    protected: false,
    restart: false,
};

/// Off by default, as Total Commander's option: the panel follows the cursor after a pause.
pub(super) const OPEN_ON_ENTER: SettingSpec = SettingSpec {
    key: TREE_OPEN_ON_ENTER_KEY,
    page: SettingPage::Folders,
    kind: SettingKind::Bool { default: false },
    label: "setting.tree.open_on_enter",
    help: "setting.tree.open_on_enter.help",
    protected: false,
    restart: false,
};

/// Off by default: the panels fill the window as before.
pub(super) const FAVORITES_COLUMN: SettingSpec = SettingSpec {
    key: FAVORITES_COLUMN_KEY,
    page: SettingPage::Appearance,
    kind: SettingKind::Bool { default: false },
    label: "setting.panels.favorites_column",
    help: "setting.panels.favorites_column.help",
    protected: false,
    restart: false,
};

/// Off by default; Ctrl+Q keeps showing Quick View in the other panel either way.
pub(super) const PREVIEW_COLUMN: SettingSpec = SettingSpec {
    key: PREVIEW_COLUMN_KEY,
    page: SettingPage::Appearance,
    kind: SettingKind::Bool { default: false },
    label: "setting.panels.preview_column",
    help: "setting.panels.preview_column.help",
    protected: false,
    restart: false,
};

/// Off by default: the preview column shows the preview alone.
pub(super) const PREVIEW_INSPECTOR: SettingSpec = SettingSpec {
    key: PREVIEW_INSPECTOR_KEY,
    page: SettingPage::Appearance,
    kind: SettingKind::Bool { default: false },
    label: "setting.panels.preview_inspector",
    help: "setting.panels.preview_inspector.help",
    protected: false,
    restart: false,
};

/// Off by default: the favorites column and the drive menu list the drives only.
pub(super) const FAVORITES_PLACES: SettingSpec = SettingSpec {
    key: FAVORITES_PLACES_KEY,
    page: SettingPage::Appearance,
    kind: SettingKind::Bool { default: false },
    label: "setting.panels.favorites_places",
    help: "setting.panels.favorites_places.help",
    protected: false,
    restart: false,
};

/// Off by default: the favorites column lists the drive menu's groups.
pub(super) const FAVORITES_SECTIONS: SettingSpec = SettingSpec {
    key: FAVORITES_SECTIONS_KEY,
    page: SettingPage::Appearance,
    kind: SettingKind::Bool { default: false },
    label: "setting.panels.favorites_sections",
    help: "setting.panels.favorites_sections.help",
    protected: false,
    restart: false,
};
