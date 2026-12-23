//! The plugins' settings (RC-100-10, RC-100-09; `docs/plugins.md` "Settings"), on the Plugins
//! page. Every `plugins.*` and `plugin.*` key is protected like `mcp.*` (`lookup::is_protected`):
//! they decide which foreign code runs and how its output is shown, so only a person in the
//! window changes them. A plugin's own settings, `plugin.<id>.<key>`, are no rows here: its
//! manifest declares them, and the engine checks them against it (`plugin_admin`).
//! `plugins.automatic_updates` comes with the store (decision 10).

use super::{SettingKind, SettingPage, SettingSpec};

/// The master switch: off, no plugin runs.
pub const ENABLED_KEY: &str = "plugins.enabled";
/// The viewer plugins are loaded in the background after the start, so the first file a viewer
/// opens does not wait for them (RC-110-48); off, they load with that first file.
pub const PRELOAD_VIEWERS_KEY: &str = "plugins.preload_viewers";
/// Failures within five minutes before a plugin is suspended until the person resumes it.
pub const CRASH_LIMIT_KEY: &str = "plugins.crash_limit";
/// The most a viewer's text output may write, in MiB.
pub const OUTPUT_LIMIT_KEY: &str = "plugins.viewer_output_limit_mib";
/// Whether a viewer plugin's coloured text (`highlighted`) shows its colours; off shows it as
/// plain text.
pub const VIEWER_TOKEN_COLORS_KEY: &str = "plugins.viewer_token_colors";
/// Which plugin shows or opens an extension, ahead of what the manifests claim:
/// `csv=<plugin id> ...`; a viewer's id decides the viewers, a packer's the packers (RC-130-06).
pub const ASSOCIATIONS_KEY: &str = "plugins.associations";
/// Instead of an id in [`ASSOCIATIONS_KEY`]: no packer opens the extension (`cpio=no-packer`). It
/// says nothing about the viewers.
pub const NO_PACKER: &str = "no-packer";
/// Unsigned packages are accepted, marked as such everywhere.
pub const DEVELOPMENT_MODE_KEY: &str = "plugins.development_mode";
/// How many of a plugin's latest calls its details show and `plugins.list` answers with; 0
/// hides the list (RC-100-75).
pub const RECENT_CALLS_SHOWN_KEY: &str = "plugins.recent_calls_shown";
/// The largest file, in MiB, a compare plugin is handed (RC-100-41); a larger pair is compared
/// by line alone, and the diff window says why.
pub const COMPARE_LIMIT_KEY: &str = "plugins.compare_limit_mib";
/// `plugins.compare_limit_mib` until a person sets it.
pub const DEFAULT_COMPARE_LIMIT_MIB: u64 = 16;
/// `plugins.recent_calls_shown` until a person sets it.
pub const DEFAULT_RECENT_CALLS_SHOWN: u32 = 10;
/// The most `plugins.recent_calls_shown` allows.
pub const MAX_RECENT_CALLS_SHOWN: i64 = 100;

pub(super) const ENABLED: SettingSpec = SettingSpec {
    key: ENABLED_KEY,
    page: SettingPage::Plugins,
    kind: SettingKind::Bool { default: true },
    label: "setting.plugins.enabled",
    help: "setting.plugins.enabled.help",
    protected: true,
    restart: false,
};

pub(super) const PRELOAD_VIEWERS: SettingSpec = SettingSpec {
    key: PRELOAD_VIEWERS_KEY,
    page: SettingPage::Plugins,
    kind: SettingKind::Bool { default: true },
    label: "setting.plugins.preload_viewers",
    help: "setting.plugins.preload_viewers.help",
    protected: true,
    restart: false,
};

pub(super) const CRASH_LIMIT: SettingSpec = SettingSpec {
    key: CRASH_LIMIT_KEY,
    page: SettingPage::Plugins,
    kind: SettingKind::Int {
        min: rc_plugin_host::MIN_CRASH_LIMIT as i64,
        max: rc_plugin_host::MAX_CRASH_LIMIT as i64,
        default: rc_plugin_host::DEFAULT_CRASH_LIMIT as i64,
    },
    label: "setting.plugins.crash_limit",
    help: "setting.plugins.crash_limit.help",
    protected: true,
    restart: false,
};

pub(super) const OUTPUT_LIMIT: SettingSpec = SettingSpec {
    key: OUTPUT_LIMIT_KEY,
    page: SettingPage::Plugins,
    kind: SettingKind::Int {
        min: 1,
        max: 4096,
        default: 256,
    },
    label: "setting.plugins.viewer_output_limit_mib",
    help: "setting.plugins.viewer_output_limit_mib.help",
    protected: true,
    restart: false,
};

pub(super) const VIEWER_TOKEN_COLORS: SettingSpec = SettingSpec {
    key: VIEWER_TOKEN_COLORS_KEY,
    page: SettingPage::Plugins,
    kind: SettingKind::Bool { default: true },
    label: "setting.plugins.viewer_token_colors",
    help: "setting.plugins.viewer_token_colors.help",
    protected: true,
    restart: false,
};

pub(super) const ASSOCIATIONS: SettingSpec = SettingSpec {
    key: ASSOCIATIONS_KEY,
    page: SettingPage::Plugins,
    kind: SettingKind::Associations { default: "" },
    label: "setting.plugins.associations",
    help: "setting.plugins.associations.help",
    protected: true,
    restart: false,
};

pub(super) const DEVELOPMENT_MODE: SettingSpec = SettingSpec {
    key: DEVELOPMENT_MODE_KEY,
    page: SettingPage::Plugins,
    kind: SettingKind::Bool { default: false },
    label: "setting.plugins.development_mode",
    help: "setting.plugins.development_mode.help",
    protected: true,
    restart: false,
};

pub(super) const RECENT_CALLS_SHOWN: SettingSpec = SettingSpec {
    key: RECENT_CALLS_SHOWN_KEY,
    page: SettingPage::Plugins,
    kind: SettingKind::Int {
        min: 0,
        max: MAX_RECENT_CALLS_SHOWN,
        default: DEFAULT_RECENT_CALLS_SHOWN as i64,
    },
    label: "setting.plugins.recent_calls_shown",
    help: "setting.plugins.recent_calls_shown.help",
    protected: true,
    restart: false,
};

pub(super) const COMPARE_LIMIT: SettingSpec = SettingSpec {
    key: COMPARE_LIMIT_KEY,
    page: SettingPage::Plugins,
    kind: SettingKind::Int {
        min: 1,
        max: 256,
        default: DEFAULT_COMPARE_LIMIT_MIB as i64,
    },
    label: "setting.plugins.compare_limit_mib",
    help: "setting.plugins.compare_limit_mib.help",
    protected: true,
    restart: false,
};
