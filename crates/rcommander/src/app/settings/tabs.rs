//! The tabs of the settings' pages (RC-100-20, RC-120-71), drawn with `theme::page_tabs`. Which rows
//! stand under which tab is one table ([`groups::PAGES`]). The tab each page shows is the app's
//! ([`Tabs`]), not the dialog's: it is kept while the window is closed, and stored for the next
//! start (`store.rs`). A jump - a menu's entry, a button, the search - names its tab
//! (`SettingsMessage::OpenTab`), and so never depends on the one kept.

mod groups;
mod store;

use iced::Element;
use rc_engine::{
    SETTINGS,
    settings::{
        MENU_BAR_STYLE_KEY, SCAN_CLAMD_ADDRESS_KEY, SCAN_ENABLED_KEY, SettingKind, SettingSpec,
        THUMBNAIL_EXPLORER_KEY, setting,
    },
};

pub use self::groups::{Group, PAGES};
pub use self::store::{Stored, load};
use super::{Page, SettingsMessage, view::schema_page, wrap};
use crate::{
    app::{Message, scan},
    i18n::t,
    theme::{Tokens, page_tabs},
};

/// A tab of a settings page; each is on one page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    /// Appearance: the language, the look, the dialogs.
    Window,
    /// Appearance: the menu bar, the button bars and the window's other bars.
    Bars,
    /// Appearance: the fonts of the lists, the terminal and the viewer.
    Fonts,
    /// Appearance: the colour themes of both modes, the WSL distributions' themes and the
    /// colours by file type (RC-100-50, RC-100-56, RC-100-43); drawn by `themes_page.rs`, not
    /// row by row.
    Themes,
    /// File lists: what a row shows, git's marks, the order of names.
    Rows,
    /// File lists: the column sets (RC-100-90), drawn by `columns_page.rs`, the widths and the
    /// automatic switch below them.
    Columns,
    /// File lists: the divider, the tree, the favorites and preview columns, the drive line.
    Layout,
    /// File lists: the thumbnails' size, caches and sources, then the disk cache's button
    /// (RC-100-89, `thumbnails_page.rs`).
    Thumbnails,
    ViewerDisplay,
    ViewerFormats,
    Start,
    Selection,
    Search,
    Drives,
    /// Folders: when the panels read their folders again.
    Refresh,
    FoldersAdvanced,
    /// The virus check's switch, its rows and the scanner's test (RC-130-64).
    VirusCheck,
    /// Keyboard: F10, the access keys, the menus' keys.
    Keys,
    /// Keyboard: every key in a table, to change (RC-100-21).
    Shortcuts,
    Shell,
    Clipboard,
    Ssh,
    /// MCP server: its switch and port, the access token.
    McpServer,
    /// MCP server: the rule of each tool class.
    McpApprovals,
    /// MCP server: the agents' calls (RC-080-66).
    McpLog,
    ProgramPaths,
    Associations,
    ServerFiles,
    Copying,
    Queue,
    Servers,
    TransfersAdvanced,
    /// Plugins: the switch, install with the preview, the table, the selected plugin's details.
    Installed,
    PluginSettings,
    PluginsAdvanced,
}

/// The tabs of `page` with their rows' keys, in their order; none for a page without.
fn groups_of(page: Page) -> &'static [Group] {
    PAGES
        .iter()
        .find(|(of, _)| *of == page)
        .map_or(&[], |(_, groups)| *groups)
}

/// The tabs of `page`, in their order; none for a page without.
pub fn of(page: Page) -> Vec<Tab> {
    groups_of(page).iter().map(|(tab, _)| *tab).collect()
}

/// The page `tab` is on.
pub fn page_of(tab: Tab) -> Page {
    PAGES
        .iter()
        .find(|(_, groups)| groups.iter().any(|(of, _)| *of == tab))
        .map_or(Page::Appearance, |(page, _)| *page)
}

pub fn title(tab: Tab) -> &'static str {
    match tab {
        Tab::Window => t!("settings.tab.window"),
        Tab::Bars => t!("settings.tab.bars"),
        Tab::Fonts => t!("settings.tab.fonts"),
        Tab::Themes => t!("settings.tab.themes"),
        Tab::Rows => t!("settings.tab.rows"),
        Tab::Columns => t!("settings.tab.columns"),
        Tab::Layout => t!("settings.tab.layout"),
        Tab::Thumbnails => t!("settings.tab.thumbnails"),
        Tab::ViewerDisplay => t!("settings.tab.viewer_display"),
        Tab::ViewerFormats => t!("settings.tab.viewer_formats"),
        Tab::Start => t!("settings.tab.start"),
        Tab::Selection => t!("settings.tab.selection"),
        Tab::Search => t!("settings.tab.search"),
        Tab::Drives => t!("settings.tab.drives"),
        Tab::Refresh => t!("settings.tab.refresh"),
        Tab::FoldersAdvanced => t!("settings.tab.folders_advanced"),
        Tab::VirusCheck => t!("settings.tab.virus_check"),
        Tab::Keys => t!("settings.tab.keys"),
        Tab::Shortcuts => t!("settings.tab.shortcuts"),
        Tab::Shell => t!("settings.tab.shell"),
        Tab::Clipboard => t!("settings.tab.clipboard"),
        Tab::Ssh => t!("settings.tab.ssh"),
        Tab::McpServer => t!("settings.tab.mcp_server"),
        Tab::McpApprovals => t!("settings.tab.mcp_approvals"),
        Tab::McpLog => t!("settings.tab.mcp_log"),
        Tab::ProgramPaths => t!("settings.tab.program_paths"),
        Tab::Associations => t!("settings.tab.associations"),
        Tab::ServerFiles => t!("settings.tab.server_files"),
        Tab::Copying => t!("settings.tab.copying"),
        Tab::Queue => t!("settings.tab.queue"),
        Tab::Servers => t!("settings.tab.servers"),
        Tab::TransfersAdvanced => t!("settings.tab.transfers_advanced"),
        Tab::Installed => t!("settings.tab.installed"),
        Tab::PluginSettings => t!("settings.tab.plugin_settings"),
        Tab::PluginsAdvanced => t!("settings.tab.plugins_advanced"),
    }
}

/// The name a tab is stored by, which never changes with a title.
pub const fn name(tab: Tab) -> &'static str {
    match tab {
        Tab::Window => "window",
        Tab::Bars => "bars",
        Tab::Fonts => "fonts",
        Tab::Themes => "themes",
        Tab::Rows => "rows",
        Tab::Columns => "columns",
        Tab::Layout => "layout",
        Tab::Thumbnails => "thumbnails",
        Tab::ViewerDisplay => "viewer_display",
        Tab::ViewerFormats => "viewer_formats",
        Tab::Start => "start",
        Tab::Selection => "selection",
        Tab::Search => "search",
        Tab::Drives => "drives",
        Tab::Refresh => "refresh",
        Tab::FoldersAdvanced => "folders_advanced",
        Tab::VirusCheck => "virus_check",
        Tab::Keys => "keys",
        Tab::Shortcuts => "shortcuts",
        Tab::Shell => "shell",
        Tab::Clipboard => "clipboard",
        Tab::Ssh => "ssh",
        Tab::McpServer => "mcp_server",
        Tab::McpApprovals => "mcp_approvals",
        Tab::McpLog => "mcp_log",
        Tab::ProgramPaths => "program_paths",
        Tab::Associations => "associations",
        Tab::ServerFiles => "server_files",
        Tab::Copying => "copying",
        Tab::Queue => "queue",
        Tab::Servers => "servers",
        Tab::TransfersAdvanced => "transfers_advanced",
        Tab::Installed => "installed",
        Tab::PluginSettings => "plugin_settings",
        Tab::PluginsAdvanced => "plugins_advanced",
    }
}

/// The tab each page shows: the one chosen, else the one stored, else its first.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Tabs {
    /// By the page's place in [`Page::ALL`]; `None` until one is chosen or read.
    shown: [Option<Tab>; Page::ALL.len()],
    store: store::Store,
}

impl Tabs {
    /// The tab `page` shows; none for a page without tabs.
    pub fn chosen(&self, page: Page) -> Option<Tab> {
        let first = groups_of(page).first().map(|(tab, _)| *tab)?;
        Some(self.shown[page as usize].unwrap_or(first))
    }

    /// `tab` shown on its page.
    pub fn choose(&mut self, tab: Tab) {
        self.shown[page_of(tab) as usize] = Some(tab);
        self.store.changed();
    }

    /// `page` opened from a menu: on its first tab.
    pub fn first(&mut self, page: Page) {
        if let Some((first, _)) = groups_of(page).first() {
            self.choose(*first);
        }
    }

    /// Ctrl+Tab (`back`: Ctrl+Shift+Tab) on `page`: its next tab, round; nothing on a page
    /// without tabs.
    pub fn turn(&mut self, page: Page, back: bool) {
        if let Some(chosen) = self.chosen(page) {
            self.choose(rcubes::tabs::turn(&of(page), &chosen, back));
        }
    }
}

/// The schema rows `page` draws under its tab `tab` (`None`: a page without tabs), on any system.
/// The keymap's deviations are the Shortcuts tab's table, never a row.
pub fn rows(page: Page, tab: Option<Tab>) -> Vec<&'static SettingSpec> {
    let rows: Vec<_> = match tab {
        Some(tab) => groups_of(page)
            .iter()
            .find(|(of, _)| *of == tab)
            .map_or(&[][..], |(_, keys)| *keys)
            .iter()
            .filter_map(|key| setting(key))
            .collect(),
        None => SETTINGS
            .iter()
            .filter(|spec| schema_page(page) == Some(spec.page))
            .collect(),
    };
    rows.into_iter()
        .filter(|spec| !matches!(spec.kind, SettingKind::Keymap { .. }))
        .collect()
}

/// Where the setting `key` is: its page and, on a page with tabs, its tab.
pub fn place(key: &str) -> Option<(Page, Option<Tab>)> {
    let tabbed = PAGES.iter().find_map(|(page, groups)| {
        let (tab, _) = groups.iter().find(|(_, keys)| keys.contains(&key))?;
        Some((*page, Some(*tab)))
    });
    tabbed.or_else(|| {
        let spec = setting(key)?;
        let page = Page::ALL
            .into_iter()
            .find(|page| schema_page(*page) == Some(spec.page))?;
        Some((page, None))
    })
}

/// Whether the schema row `key` is drawn on this system: the menu bar's style (RC-100-66) and
/// Explorer's thumbnails (RC-100-89) only on Windows, the one system where they choose anything;
/// ClamAV's address (RC-130-63) everywhere but there.
pub fn here(key: &str) -> bool {
    here_on(key, cfg!(windows))
}

/// Whether the row `key` is drawn now: of the virus check only its switch while that is off - as
/// the engine has it, or as `drafted` in the open dialog (RC-130-64).
pub fn shown_now(key: &str, drafted: bool) -> bool {
    !key.starts_with("scan.") || key == SCAN_ENABLED_KEY || drafted || scan::known::on()
}

fn here_on(key: &str, windows: bool) -> bool {
    if key == SCAN_CLAMD_ADDRESS_KEY {
        return !windows;
    }
    ![MENU_BAR_STYLE_KEY, THUMBNAIL_EXPLORER_KEY].contains(&key) || windows
}

/// The tabs of `page` over its content, `chosen` marked.
pub fn strip<'a>(page: Page, chosen: Tab, tokens: &'static Tokens) -> Element<'a, Message> {
    let tabs: Vec<(Tab, &'static str)> =
        of(page).into_iter().map(|tab| (tab, title(tab))).collect();
    page_tabs::strip(
        &tabs,
        chosen,
        "settings.tabs",
        |tab| wrap(SettingsMessage::Tab(tab)),
        tokens,
    )
}

#[cfg(test)]
#[path = "tabs_tests.rs"]
mod tests;
