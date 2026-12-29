//! The file lists' column widths and the divider between the panels (RC-010-20): dragged in the
//! window, stored here, shared by both panels. A width is in pixels at the default list font
//! size; the window scales it with the chosen size (RC-010-17). The owner column is switched on
//! here too (RC-060-02), the menu bar off (RC-080-18) and its style (RC-100-66), and the column
//! sets' automatic switch by folder (RC-100-90). None is protected.

use super::{Choice, SettingKind, SettingPage, SettingSpec};
use crate::columns::{AUTO_DEFAULT_KEY, AUTO_SWITCH_KEY};

/// The extension column's width.
pub const EXT_WIDTH_KEY: &str = "columns.ext_width";
/// The size column's width.
pub const SIZE_WIDTH_KEY: &str = "columns.size_width";
/// The packed size column's width, inside an archive.
pub const PACKED_WIDTH_KEY: &str = "columns.packed_width";
/// The date column's width.
pub const DATE_WIDTH_KEY: &str = "columns.date_width";
/// The rights column's width, on a server.
pub const RIGHTS_WIDTH_KEY: &str = "columns.rights_width";
/// The owner column's width (RC-060-02).
pub const OWNER_WIDTH_KEY: &str = "columns.owner_width";
/// Whether the file lists show the owner column where the backend names owners (RC-060-02).
pub const OWNER_COLUMN_KEY: &str = "columns.owner";
/// The left panel's share of the panels' width, in per mille.
pub const PANEL_SPLIT_KEY: &str = "panels.split_permille";
/// Whether the menu bar shows at the window's top (RC-080-18).
pub const MENU_BAR_KEY: &str = "appearance.menu_bar";
/// The easy view (RC-130-103): the window without its button bars, its command line, the side
/// columns and the separate tree, with short menus. It covers those settings and changes none.
pub const EASY_VIEW_KEY: &str = "appearance.easy_view";
/// Which menu bar Windows shows (RC-100-66): `drawn`, the bar rCommander draws in the theme's
/// colours, or `native`, the Win32 menu. Linux always draws the bar, macOS always uses its own.
pub const MENU_BAR_STYLE_KEY: &str = "appearance.menu_bar_style";

/// The widest a fixed column gets.
const MAX_WIDTH: i64 = 640;

const fn width(
    key: &'static str,
    min: i64,
    default: i64,
    label: &'static str,
    help: &'static str,
) -> SettingSpec {
    SettingSpec {
        key,
        page: SettingPage::FileLists,
        kind: SettingKind::Int {
            min,
            max: MAX_WIDTH,
            default,
        },
        label,
        help,
        protected: false,
        restart: false,
    }
}

pub(super) const EXT_WIDTH: SettingSpec = width(
    EXT_WIDTH_KEY,
    24,
    56,
    "setting.columns.ext_width",
    "setting.columns.ext_width.help",
);
pub(super) const SIZE_WIDTH: SettingSpec = width(
    SIZE_WIDTH_KEY,
    40,
    96,
    "setting.columns.size_width",
    "setting.columns.size_width.help",
);
pub(super) const PACKED_WIDTH: SettingSpec = width(
    PACKED_WIDTH_KEY,
    40,
    96,
    "setting.columns.packed_width",
    "setting.columns.packed_width.help",
);
pub(super) const DATE_WIDTH: SettingSpec = width(
    DATE_WIDTH_KEY,
    48,
    128,
    "setting.columns.date_width",
    "setting.columns.date_width.help",
);
pub(super) const RIGHTS_WIDTH: SettingSpec = width(
    RIGHTS_WIDTH_KEY,
    40,
    84,
    "setting.columns.rights_width",
    "setting.columns.rights_width.help",
);
pub(super) const OWNER_WIDTH: SettingSpec = width(
    OWNER_WIDTH_KEY,
    40,
    120,
    "setting.columns.owner_width",
    "setting.columns.owner_width.help",
);
/// Off by default, as Total Commander shows no owner until a column set asks for it.
pub(super) const OWNER_COLUMN: SettingSpec = SettingSpec {
    key: OWNER_COLUMN_KEY,
    page: SettingPage::FileLists,
    kind: SettingKind::Bool { default: false },
    label: "setting.columns.owner",
    help: "setting.columns.owner.help",
    protected: false,
    restart: false,
};
pub(super) const PANEL_SPLIT: SettingSpec = SettingSpec {
    key: PANEL_SPLIT_KEY,
    page: SettingPage::FileLists,
    kind: SettingKind::Int {
        min: 100,
        max: 900,
        default: 500,
    },
    label: "setting.panels.split_permille",
    help: "setting.panels.split_permille.help",
    protected: false,
    restart: false,
};
/// On by default: the menu bar is the native way into every command (RC-080-18).
pub(super) const MENU_BAR: SettingSpec = SettingSpec {
    key: MENU_BAR_KEY,
    page: SettingPage::Appearance,
    kind: SettingKind::Bool { default: true },
    label: "setting.appearance.menu_bar",
    help: "setting.appearance.menu_bar.help",
    protected: false,
    restart: false,
};

/// Off by default, and nothing asks at the first start (owner, 2026-12-28).
pub(super) const EASY_VIEW: SettingSpec = SettingSpec {
    key: EASY_VIEW_KEY,
    page: SettingPage::Appearance,
    kind: SettingKind::Bool { default: false },
    label: "setting.appearance.easy_view",
    help: "setting.appearance.easy_view.help",
    protected: false,
    restart: false,
};

const MENU_BAR_STYLES: &[Choice] = &[
    Choice {
        value: "drawn",
        label: "setting.appearance.menu_bar_style.drawn",
    },
    Choice {
        value: "native",
        label: "setting.appearance.menu_bar_style.native",
    },
];

/// Drawn by default: the Win32 menu knows only light and one dark grey, not the themes
/// (owner 2026-11-01, RC-100-66); while a screen reader runs and nothing is stored, the window
/// takes the Win32 menu, the part of it a screen reader reads (RC-110-79). Switched without a
/// restart.
pub(super) const MENU_BAR_STYLE: SettingSpec = SettingSpec {
    key: MENU_BAR_STYLE_KEY,
    page: SettingPage::Appearance,
    kind: SettingKind::Choice {
        choices: MENU_BAR_STYLES,
        default: "drawn",
    },
    label: "setting.appearance.menu_bar_style",
    help: "setting.appearance.menu_bar_style.help",
    protected: false,
    restart: false,
};

/// On by default, as Total Commander's "Auto switch mode" once a rule is set: a panel entering a
/// folder a column set's mask matches shows that set (RC-100-90).
pub(super) const AUTO_SWITCH: SettingSpec = SettingSpec {
    key: AUTO_SWITCH_KEY,
    page: SettingPage::FileLists,
    kind: SettingKind::Bool { default: true },
    label: "setting.columns.auto_switch",
    help: "setting.columns.auto_switch.help",
    protected: false,
    restart: false,
};

const AUTO_DEFAULTS: &[Choice] = &[
    Choice {
        value: "unchanged",
        label: "setting.columns.auto_default.unchanged",
    },
    Choice {
        value: "full",
        label: "setting.columns.auto_default.full",
    },
    Choice {
        value: "brief",
        label: "setting.columns.auto_default.brief",
    },
];

/// Where no mask matches the view stays, as Total Commander's `<default>` mode leaves it
/// "unchanged" (RC-100-90).
pub(super) const AUTO_DEFAULT: SettingSpec = SettingSpec {
    key: AUTO_DEFAULT_KEY,
    page: SettingPage::FileLists,
    kind: SettingKind::Choice {
        choices: AUTO_DEFAULTS,
        default: "unchanged",
    },
    label: "setting.columns.auto_default",
    help: "setting.columns.auto_default.help",
    protected: false,
    restart: false,
};
