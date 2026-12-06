//! The settings schema: every setting the dialog shows and `settings.get` reads, with its type,
//! default, page and i18n keys.
//!
//! Only settings the code reads today are here. The MCP token and the per-class policy are not
//! rows: the token is a secret (shown only to copy), the policy has its own type in `rc-mcp`;
//! both are protected like every `mcp.*` key. The rows of one area are in `schema/<area>.rs`
//! (the modules below); how a value is checked against its row is `schema/check.rs`.

pub(super) mod archive;
pub(super) mod associations;
pub(super) mod backup;
pub(super) mod button_bar;
mod check;
pub(super) mod checksum;
mod choices;
mod colours;
mod compare;
mod delete;
pub(super) mod disk_usage;
mod drive_line;
pub(super) mod drives;
mod exchange;
mod file_ops;
mod folders;
mod fonts;
pub(super) mod ftp;
pub(super) mod git;
pub(super) mod inventory;
mod keys;
mod language;
pub(super) mod layout;
pub(super) mod login_scripts;
mod lookup;
mod macos;
mod mcp;
mod mouse;
mod panel_lists;
mod plugins;
mod quick_search;
pub(super) mod remote_edit;
pub(super) mod search;
pub(super) mod sftp;
pub(super) mod sort;
mod ssh_agent;
pub(super) mod ssh_certificates;
pub(super) mod ssh_forwards;
pub(super) mod terminal;
mod themes;
pub(super) mod thumbnails;
pub(super) mod totp;
mod transfers;
pub(super) mod tree;
mod types;
pub(super) mod update;
mod vault;
pub(super) mod viewer;
pub(super) mod watch;
mod windows;
pub(super) mod workspaces;
pub(super) mod wsl_themes;

pub use archive::ARCHIVE_ENTER_KEY;
pub use check::parse_associations;
pub use colours::{
    COLOUR_KEYS, COLOUR_RULES_KEY, COLOUR_TOKENS, ColourRule, MAX_COLOUR_RULES, colour_key,
    colour_value, parse_colour_rules, write_colour_rules,
};
pub use compare::{COMPARE_ARGS_KEY, COMPARE_TOOL_KEY};
pub use delete::PERMANENT_WITHOUT_TRASH_KEY;
pub use drive_line::{DRIVE_LINE_BUTTONS_KEY, DRIVE_LINE_VOLUME_KEY};
pub use exchange::{
    EXPORT_CONNECTIONS_KEY, EXPORT_ENCRYPTED_KEY, EXPORT_HOTLIST_KEY, EXPORT_SETTINGS_KEY,
    EXPORT_TRUST_KEY,
};
pub use file_ops::{COPY_LINKS_KEY, RENAME_SELECTION_DIALOG_KEY, RENAME_UNDO_ON_FAILURE_KEY};
pub use fonts::{
    DEFAULT_FONT_SIZE, LIST_FONT_KEY, LIST_FONT_SIZE_KEY, MARK_HIDDEN_KEY, MAX_FONT_SIZE,
    MIN_FONT_SIZE, NAME_CUT_KEY, NAME_TIP_DELAY_KEY, TERMINAL_FONT_KEY, TERMINAL_FONT_SIZE_KEY,
    VIEWER_FONT_KEY, VIEWER_FONT_SIZE_KEY,
};
pub use keys::{
    CONFIRM_QUIT_KEY, CONNECTIONS_FOCUS_LIST_KEY, CONTEXT_MENU_KEYS_KEY, F10_KEY, KEYMAP_KEY,
    UNDERLINE_ACCESS_KEYS_KEY,
};
pub use language::LANGUAGE_KEY;
pub use lookup::{is_protected, setting};
pub use macos::{MACOS_CMD_AS_CTRL_KEY, MACOS_LOOK_KEY};
pub use mcp::{
    MCP_ASK_OUTSIDE_PANELS_KEY, MCP_AUDIT_LOG_KEY, MCP_CODE_MODE_KEY, MCP_EXEC_SESSION_MINUTES_KEY,
    MCP_HEADLESS_CODE_KEY, MCP_TOKEN_ROTATE_ON_START_KEY,
};
pub use mouse::{CLICK_CLEARS_MARKS_KEY, CLICK_RENAMES_KEY, TAB_DRAG_KEY};
pub use plugins::{
    ASSOCIATIONS_KEY, COMPARE_LIMIT_KEY, CRASH_LIMIT_KEY, DEFAULT_COMPARE_LIMIT_MIB,
    DEFAULT_RECENT_CALLS_SHOWN, DEVELOPMENT_MODE_KEY, ENABLED_KEY, OUTPUT_LIMIT_KEY,
    PRELOAD_VIEWERS_KEY, RECENT_CALLS_SHOWN_KEY, VIEWER_TOKEN_COLORS_KEY,
};
pub use quick_search::{
    QUICK_SEARCH_ANYWHERE_KEY, QUICK_SEARCH_CASE_KEY, QUICK_SEARCH_FILTERS_KEY,
    QUICK_SEARCH_KEYS_KEY,
};
pub use ssh_agent::AGENT_MAX_KEYS_KEY;
pub use themes::{CONNECTION_THEMES_KEY, THEME_DARK_KEY, THEME_KEY, THEME_LIGHT_KEY};
pub use transfers::{
    HIDE_SINGLE_LANE_KEY, ONE_JOB_PER_ITEM_KEY, QUEUE_WINDOW_OWN_KEY, SHOW_AT_ONCE_KEY,
    STRIP_ROWS_KEY, TOOLS_AT_ONCE_KEY, TOTAL_SPEED_KEY, TRANSFER_BUFFER_KEY,
    TRANSFER_PER_CONNECTION_KEY, TRANSFER_RETRY_COUNT_KEY, TRANSFER_RETRY_DELAY_KEY,
    TRANSFER_TOTAL_KEY,
};
pub use update::{
    UPDATE_AUTO_KEY, UPDATE_CHANNEL_KEY, UPDATE_CHECK_KEY, UPDATE_IDLE_KEY, UPDATE_INTERVAL_KEY,
    UPDATE_PROXY_KEY, UPDATE_RETENTION_KEY, UPDATE_SOURCE_KEY, UPDATE_WHATS_NEW_KEY,
};
pub use windows::{BUTTON_ICONS_KEY, DIALOG_WINDOWS_KEY, GPU_LOSS_NOTICE_KEY};

/// The longest text or path a setting takes.
const MAX_TEXT: usize = 4096;

pub use types::{Choice, SettingKind, SettingPage, SettingSpec};

/// The folder the left panel starts in; empty for the home folder.
pub const LEFT_START_KEY: &str = "folders.left_start";
/// The folder the right panel starts in; empty for the home folder.
pub const RIGHT_START_KEY: &str = "folders.right_start";
/// The shell a new terminal runs; empty for the first one found.
pub const SHELL_KEY: &str = "terminal.default_shell";

/// The file lists' icons: off, generic or native (RC-010-10).
pub const FILE_ICONS_KEY: &str = "appearance.file_icons";
/// Whether the function-key bar shows at the bottom of the window.
pub const FKEY_BAR_KEY: &str = "appearance.function_key_bar";
/// Whether F7 offers the name under the cursor as the new folder's name (owner, 2026-10-19).
pub const MKDIR_PREFILL_KEY: &str = "mkdir.prefill_cursor_name";
/// Whether that name is a file's without its extension (owner, 2026-12-08, RC-120-11).
pub const MKDIR_STRIP_EXTENSION_KEY: &str = "mkdir.prefill_without_extension";
/// Whether every other row of the file lists and tables is tinted (RC-080-08).
pub const ALTERNATE_ROWS_KEY: &str = "appearance.alternate_rows";
/// Whether the inactive panel's cursor row carries a 1-px outline in the theme's
/// `cursor_outline_inactive` (RC-110-96): off, as before RC-110-77; on for low vision.
pub const INACTIVE_CURSOR_OUTLINE_KEY: &str = "appearance.inactive_cursor_outline";
/// The program F3 opens a file with; empty for the system's program.
pub const VIEWER_KEY: &str = "files.viewer";
/// The program F4 and Shift+F4 open a file with; empty for Notepad (Windows) or `$EDITOR`.
pub const EDITOR_KEY: &str = "files.editor";
/// Whether Num+, Num- and Shift+F2 select folders too, not only files (RC-020-08).
pub const SELECT_FOLDERS_KEY: &str = "selection.include_folders";
/// Whether Space moves the cursor to the next entry after flipping its selection, as Insert
/// does; off, the cursor stays on the entry (owner, 2026-10-24).
pub const SPACE_MOVES_DOWN_KEY: &str = "selection.space_moves_down";
/// Whether a panel's terminal follows the panel's folder (RC-040-04).
pub const FOLLOW_PANEL_KEY: &str = "terminal.follow_panel";
/// Whether a panel turning back to its files shows the folder its terminal reported.
pub const PANEL_FOLLOWS_KEY: &str = "terminal.panel_follows";
/// Whether a new shell starts with the app's shell integration (folder and prompt reports).
pub const INTEGRATION_KEY: &str = "terminal.shell_integration";

/// Every setting, in the dialog's order.
pub const SETTINGS: &[SettingSpec] = &[
    language::LANGUAGE,
    themes::THEME,
    themes::THEME_LIGHT,
    themes::THEME_DARK,
    themes::CONNECTION_THEMES,
    wsl_themes::WSL_THEMES,
    SettingSpec {
        key: FKEY_BAR_KEY,
        page: SettingPage::Appearance,
        kind: SettingKind::Bool { default: true },
        label: "setting.appearance.function_key_bar",
        help: "setting.appearance.function_key_bar.help",
        protected: false,
        restart: false,
    },
    button_bar::BUTTON_BAR,
    button_bar::VERTICAL_BUTTON_BAR,
    button_bar::HORIZONTAL_BAR,
    button_bar::VERTICAL_BAR,
    button_bar::ICON_SIZE,
    button_bar::BUTTON_PADDING,
    button_bar::FLAT,
    button_bar::DRIVE_BAR,
    button_bar::COMMAND_LINE,
    button_bar::STATUS_BAR,
    SettingSpec {
        key: ALTERNATE_ROWS_KEY,
        page: SettingPage::Appearance,
        kind: SettingKind::Bool { default: true },
        label: "setting.appearance.alternate_rows",
        help: "setting.appearance.alternate_rows.help",
        protected: false,
        restart: false,
    },
    SettingSpec {
        key: INACTIVE_CURSOR_OUTLINE_KEY,
        page: SettingPage::Appearance,
        kind: SettingKind::Bool { default: false },
        label: "setting.appearance.inactive_cursor_outline",
        help: "setting.appearance.inactive_cursor_outline.help",
        protected: false,
        restart: false,
    },
    layout::MENU_BAR,
    layout::MENU_BAR_STYLE,
    macos::MACOS_LOOK,
    fonts::LIST_FONT,
    fonts::LIST_FONT_SIZE,
    fonts::NAME_CUT,
    fonts::NAME_TIP_DELAY,
    fonts::MARK_HIDDEN,
    fonts::TERMINAL_FONT,
    fonts::TERMINAL_FONT_SIZE,
    fonts::VIEWER_FONT,
    fonts::VIEWER_FONT_SIZE,
    viewer::MARKDOWN_PREVIEW,
    viewer::MARKDOWN_SELECT,
    viewer::MARKDOWN_HIGHLIGHT,
    viewer::PICTURE_MEGAPIXELS,
    viewer::DOS_EXTENSIONS,
    viewer::DOS_TIGHT_LINES,
    viewer::TEXT_ZOOM,
    viewer::TEXT_ZOOM_KEEP,
    viewer::EXIF,
    viewer::STEP_THROUGH_SELECTION,
    viewer::CERTIFICATES,
    viewer::CERT_EXPIRY_WARNING_DAYS,
    viewer::QUICK_VIEW_PAUSE,
    layout::EXT_WIDTH,
    layout::SIZE_WIDTH,
    layout::PACKED_WIDTH,
    layout::DATE_WIDTH,
    layout::RIGHTS_WIDTH,
    layout::OWNER_WIDTH,
    layout::OWNER_COLUMN,
    layout::AUTO_SWITCH,
    layout::AUTO_DEFAULT,
    layout::PANEL_SPLIT,
    tree::SEPARATE_TREE,
    tree::TREE_WIDTH,
    tree::FAVORITES_COLUMN,
    tree::PREVIEW_COLUMN,
    drive_line::VOLUME,
    drive_line::BUTTONS,
    thumbnails::SIZE,
    thumbnails::DISK_CACHE,
    thumbnails::CACHE_MB,
    thumbnails::REMOTE,
    thumbnails::EXPLORER,
    folders::LEFT_START,
    folders::RIGHT_START,
    workspaces::APPLY_MODE,
    workspaces::ON_START,
    panel_lists::FILTER_PER_TAB,
    panel_lists::CONFIRM_CLOSE_ALL,
    panel_lists::FREQUENT_SHOWN,
    panel_lists::PROGRAMS,
    panel_lists::IGNORE_ENABLED,
    panel_lists::IGNORE_ENTRIES,
    quick_search::KEYS,
    quick_search::ANYWHERE,
    quick_search::CASE_SENSITIVE,
    quick_search::FILTERS,
    search::ARCHIVES_DEFAULT,
    search::EVERYTHING,
    disk_usage::SIZE,
    disk_usage::LARGEST,
    archive::ENTER_OPENS,
    archive::DECODER_MEMORY,
    archive::VERIFY_UPDATE,
    checksum::ENTER_VERIFIES,
    SettingSpec {
        key: SELECT_FOLDERS_KEY,
        page: SettingPage::Folders,
        kind: SettingKind::Bool { default: false },
        label: "setting.selection.include_folders",
        help: "setting.selection.include_folders.help",
        protected: false,
        restart: false,
    },
    SettingSpec {
        key: SPACE_MOVES_DOWN_KEY,
        page: SettingPage::Folders,
        kind: SettingKind::Bool { default: true },
        label: "setting.selection.space_moves_down",
        help: "setting.selection.space_moves_down.help",
        protected: false,
        restart: false,
    },
    mouse::CLICK_CLEARS_MARKS,
    mouse::CLICK_RENAMES,
    mouse::TAB_DRAG,
    drives::FOLLOW_OTHER_PANEL,
    drives::FOLLOW_ON_OWN_DRIVE,
    drives::REFRESH_ON_FOCUS,
    drives::REFRESH_ON_FOCUS_NETWORK,
    drives::PORTABLE_DEVICES,
    drives::DEVICE_TRANSFER_HINT,
    drives::SHOW_CONNECTIONS,
    git::STATUS,
    git::IGNORED,
    git::BRANCH,
    watch::WATCH,
    watch::WATCH_CHANGES,
    watch::WATCH_NETWORK,
    watch::WATCH_EXCLUDE,
    watch::WATCH_BACKGROUND,
    watch::REFRESH_ON_PROMPT,
    tree::OPEN_ON_ENTER,
    sort::SORT_NAMES,
    sort::SORT_NUMBERS,
    SettingSpec {
        key: SHELL_KEY,
        page: SettingPage::Terminal,
        kind: SettingKind::Id { default: "" },
        label: "setting.terminal.default_shell",
        help: "setting.terminal.default_shell.help",
        protected: false,
        restart: false,
    },
    SettingSpec {
        key: FOLLOW_PANEL_KEY,
        page: SettingPage::Terminal,
        kind: SettingKind::Bool { default: true },
        label: "setting.terminal.follow_panel",
        help: "setting.terminal.follow_panel.help",
        protected: false,
        restart: false,
    },
    SettingSpec {
        key: PANEL_FOLLOWS_KEY,
        page: SettingPage::Terminal,
        kind: SettingKind::Bool { default: true },
        label: "setting.terminal.panel_follows",
        help: "setting.terminal.panel_follows.help",
        protected: false,
        restart: false,
    },
    terminal::INTEGRATION,
    login_scripts::WARN_SECRET_PROMPT,
    terminal::END_PROGRAMS,
    terminal::COPY_CTRL_C,
    terminal::COPY_RIGHT_CLICK,
    terminal::COPY_ON_SELECT,
    terminal::PASTE_CTRL_V,
    terminal::PASTE_RIGHT_CLICK,
    terminal::OSC52_COPY,
    terminal::OSC52_REMOTE,
    terminal::SHIFT_SELECTS,
    terminal::PASTE_IMAGE,
    keys::F10,
    keys::UNDERLINE_ACCESS_KEYS,
    keys::CONTEXT_MENU_KEYS,
    keys::CONNECTIONS_FOCUS_LIST,
    macos::MACOS_CMD_AS_CTRL,
    keys::KEYMAP,
    vault::IDLE_LOCK,
    vault::MAX_UNLOCKED,
    vault::LOCK_ON_SESSION_LOCK,
    vault::WINCRED_SOURCE,
    vault::SHARED_CREDENTIALS,
    vault::CHECKOUT_KEEP_REASON,
    mcp::HTTP_ENABLED,
    mcp::HTTP_PORT,
    mcp::HEADLESS_CODE,
    mcp::EXEC_SESSION_MINUTES,
    mcp::ASK_OUTSIDE_PANELS,
    mcp::TOKEN_ROTATE_ON_START,
    mcp::AUDIT_LOG,
    mcp::CODE_MODE,
    // Protected: the program that runs on F3 and F4 is a person's choice, never an agent's.
    SettingSpec {
        key: VIEWER_KEY,
        page: SettingPage::Programs,
        kind: SettingKind::Path { default: "" },
        label: "setting.files.viewer",
        help: "setting.files.viewer.help",
        protected: true,
        restart: false,
    },
    SettingSpec {
        key: FILE_ICONS_KEY,
        page: SettingPage::Appearance,
        kind: SettingKind::Choice {
            choices: choices::FILE_ICONS,
            default: "native",
        },
        label: "setting.appearance.file_icons",
        help: "setting.appearance.file_icons.help",
        protected: false,
        restart: false,
    },
    SettingSpec {
        key: EDITOR_KEY,
        page: SettingPage::Programs,
        kind: SettingKind::Path { default: "" },
        label: "setting.files.editor",
        help: "setting.files.editor.help",
        protected: true,
        restart: false,
    },
    git::PROGRAM,
    archive::UNRAR_PATH,
    associations::FILE_ASSOCIATIONS,
    associations::ENABLED,
    associations::ALL_MATCHES,
    remote_edit::UPLOAD,
    remote_edit::CHECK_SERVER_CHANGES,
    remote_edit::OPEN_PROGRAMS,
    transfers::BUFFER,
    transfers::PER_CONNECTION,
    transfers::TOTAL,
    transfers::RETRY_COUNT,
    transfers::RETRY_DELAY,
    keys::CONFIRM_QUIT,
    delete::PERMANENT_WITHOUT_TRASH,
    file_ops::COPY_LINKS,
    file_ops::RENAME_UNDO_ON_FAILURE,
    file_ops::RENAME_SELECTION_DIALOG,
    SettingSpec {
        key: MKDIR_PREFILL_KEY,
        page: SettingPage::Transfers,
        kind: SettingKind::Bool { default: true },
        label: "setting.mkdir.prefill_cursor_name",
        help: "setting.mkdir.prefill_cursor_name.help",
        protected: false,
        restart: false,
    },
    SettingSpec {
        key: MKDIR_STRIP_EXTENSION_KEY,
        page: SettingPage::Transfers,
        kind: SettingKind::Bool { default: true },
        label: "setting.mkdir.prefill_without_extension",
        help: "setting.mkdir.prefill_without_extension.help",
        protected: false,
        restart: false,
    },
    transfers::ONE_JOB_PER_ITEM,
    transfers::QUEUE_WINDOW_OWN,
    transfers::STRIP_ROWS,
    transfers::SHOW_AT_ONCE,
    transfers::TOTAL_SPEED,
    transfers::HIDE_SINGLE_LANE,
    transfers::TOOLS_AT_ONCE,
    windows::DIALOG_WINDOWS,
    windows::BUTTON_ICONS,
    colours::LIGHT_TEXT,
    colours::LIGHT_BACKGROUND,
    colours::LIGHT_STRIPE,
    colours::LIGHT_CURSOR,
    colours::LIGHT_CURSOR_INACTIVE,
    colours::LIGHT_CURSOR_TEXT,
    colours::LIGHT_MARKED,
    colours::LIGHT_ACCENT,
    colours::DARK_TEXT,
    colours::DARK_BACKGROUND,
    colours::DARK_STRIPE,
    colours::DARK_CURSOR,
    colours::DARK_CURSOR_INACTIVE,
    colours::DARK_CURSOR_TEXT,
    colours::DARK_MARKED,
    colours::DARK_ACCENT,
    colours::RULES,
    windows::GPU_LOSS_NOTICE,
    exchange::EXPORT_SETTINGS,
    exchange::EXPORT_CONNECTIONS,
    exchange::EXPORT_TRUST,
    exchange::EXPORT_HOTLIST,
    exchange::EXPORT_ENCRYPTED,
    plugins::ENABLED,
    plugins::PRELOAD_VIEWERS,
    plugins::CRASH_LIMIT,
    plugins::OUTPUT_LIMIT,
    plugins::VIEWER_TOKEN_COLORS,
    plugins::ASSOCIATIONS,
    plugins::DEVELOPMENT_MODE,
    plugins::RECENT_CALLS_SHOWN,
    plugins::COMPARE_LIMIT,
    ssh_agent::AGENT_MAX_KEYS,
    ssh_certificates::SSH_CERTIFICATES,
    totp::TOTP_AUTOFILL,
    ssh_forwards::FORWARDS_LAN,
    ssh_forwards::FORWARD_RECONNECT,
    ssh_forwards::FORWARDS_IN_STATUS_BAR,
    backup::KEEP,
    ftp::RESOLVE_LINKS,
    ftp::ASK_PLAINTEXT,
    sftp::CASE,
    sftp::UPLOAD_RIGHTS,
    inventory::REFRESH_MINUTES,
    update::CHECK_ENABLED,
    update::CHECK_INTERVAL,
    update::CHANNEL,
    update::SOURCE,
    update::PROXY,
    update::WHATS_NEW,
    update::AUTO_INSTALL,
    update::IDLE_MINUTES,
    update::RETENTION_DAYS,
    compare::TOOL,
    compare::ARGS,
];
