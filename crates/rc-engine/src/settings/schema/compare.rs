//! The external compare tool (RC-100-94), Total Commander's `CompareTool=`: set, Compare by
//! content (Ctrl+Shift+F3, the overwrite question's Compare, a row of Synchronize dirs) starts it
//! with the two files instead of the diff window, Shift keeps the diff window. All three settings
//! are protected: the program that runs and what it is handed are a person's choice, never an
//! agent's.

use super::{Choice, SettingKind, SettingPage, SettingSpec};
use crate::compare::{external::DEFAULT_ARGS, preset::CUSTOM};

/// Which tool the compare starts: `custom` (the program below) or a named tool.
pub const COMPARE_PRESET_KEY: &str = "compare.external_preset";
/// The external compare program; empty for the diff window.
pub const COMPARE_TOOL_KEY: &str = "compare.external_tool";
/// Its arguments: `%1` the left file, `%2` the right one.
pub const COMPARE_ARGS_KEY: &str = "compare.external_args";

const PRESET_CHOICES: &[Choice] = &[
    Choice {
        value: CUSTOM,
        label: "setting.compare.external_preset.custom",
    },
    Choice {
        value: "file_merge",
        label: "setting.compare.external_preset.file_merge",
    },
    Choice {
        value: "kaleidoscope",
        label: "setting.compare.external_preset.kaleidoscope",
    },
    Choice {
        value: "beyond_compare",
        label: "setting.compare.external_preset.beyond_compare",
    },
    Choice {
        value: "araxis_merge",
        label: "setting.compare.external_preset.araxis_merge",
    },
    Choice {
        value: "winmerge",
        label: "setting.compare.external_preset.winmerge",
    },
];

pub(super) const PRESET: SettingSpec = SettingSpec {
    key: COMPARE_PRESET_KEY,
    page: SettingPage::Programs,
    kind: SettingKind::Choice {
        choices: PRESET_CHOICES,
        default: CUSTOM,
    },
    label: "setting.compare.external_preset",
    help: "setting.compare.external_preset.help",
    protected: true,
    restart: false,
};

pub(super) const TOOL: SettingSpec = SettingSpec {
    key: COMPARE_TOOL_KEY,
    page: SettingPage::Programs,
    kind: SettingKind::Path { default: "" },
    label: "setting.compare.external_tool",
    help: "setting.compare.external_tool.help",
    protected: true,
    restart: false,
};

pub(super) const ARGS: SettingSpec = SettingSpec {
    key: COMPARE_ARGS_KEY,
    page: SettingPage::Programs,
    kind: SettingKind::Arguments {
        default: DEFAULT_ARGS,
    },
    label: "setting.compare.external_args",
    help: "setting.compare.external_args.help",
    protected: true,
    restart: false,
};
