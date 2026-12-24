//! The Themes tab of the Appearance page (RC-100-50; the Colours tab of RC-100-43 before): the
//! theme of the light and of the dark mode, each a pick list that edits the draft like any
//! setting; the list of every theme with a tile of its colours and New, Duplicate, Rename, Edit
//! and Delete; a file field with Import and Export of a `.rctheme` file; and the colours by file
//! type, which stay global.
//!
//! Only own themes change: New and Duplicate make one (`theme.save`) and open it in the editor
//! (`editor.rs`), whose live preview recolours the window; the theme a mode draws with is not
//! deleted. A file is read and written off the window's thread (`file.rs`) and checked whole by
//! the engine's rules before it is saved; a name another own theme has asks whether to replace
//! it, to take another name or to stop. A theme deleted and an export over a file that is there ask
//! first (`question.rs`, RC-130-55). What the tab reads - the themes, the chosen ones, the
//! rules - is applied to the window at the start and on every change ([`read`]); the colours of
//! RC-100-43 become a Custom theme on the way ([`adopt_colours`]). The themes of the connections'
//! panels and whether they apply (RC-100-51, `theme/themes/connections.rs`) are read with them,
//! again after every change of the connection tree; so are the WSL distributions' themes
//! (RC-100-56), which the tab's own section edits on Windows (`wsl.rs`). Each row of the list
//! names the environments that use its theme, and its context menu uses the theme for one of them
//! or presses one of the row's buttons (RC-110-09, `usage.rs`, `menu.rs`).

mod actions;
mod editor;
mod editor_view;
mod file;
mod labels;
mod menu;
mod menu_view;
mod question;
mod usage;
mod view;
mod wsl;

use iced::Task;
use rc_db::Db;
use rc_engine::settings::{
    COLOUR_KEYS, COLOUR_RULES_KEY, CONNECTION_THEMES_KEY, THEME_DARK_KEY, THEME_LIGHT_KEY,
    WSL_THEMES_KEY, parse_wsl_themes, stored_bool, stored_setting,
    themes::{self, ImportedTheme, Theme, ThemesOutcome, ThemesState, adopt_colours},
};
use serde_json::Value;

pub use self::editor::EditorMsg;
pub(super) use self::menu::SCROLL_ID;
pub(super) use self::menu_view::with_menu;
pub(super) use self::view::view;
use super::{SettingsMessage, wrap};
use crate::{
    app::{App, Effect, Message},
    theme,
};

/// What the tab and the window read: the themes, the chosen ones and the rules by file type.
#[derive(Debug, Clone)]
pub struct ThemesRead {
    pub state: ThemesState,
    pub rules: String,
    /// The connections' and the WSL distributions' themes and `appearance.connection_themes`
    /// (RC-100-51, RC-100-56).
    pub connections: theme::themes::Assigned,
}

/// The text setting `key` in force.
async fn stored_text(db: &Db, key: &str) -> String {
    stored_setting(db, key)
        .await
        .as_ref()
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

/// Takes the colours of RC-100-43 into themes, then reads the themes and the rules.
pub async fn read(db: Db) -> ThemesRead {
    if let Err(error) = adopt_colours(&db).await {
        tracing::warn!(%error, "the chosen list colours cannot become a theme");
    }
    let state = themes::load(&db).await;
    let rules = stored_text(&db, COLOUR_RULES_KEY).await;
    let distros = parse_wsl_themes(&stored_text(&db, WSL_THEMES_KEY).await).unwrap_or_default();
    let rows = db.connection_themes().await.unwrap_or_else(|error| {
        tracing::warn!(%error, "the connections' themes cannot be read; the window's apply");
        Vec::new()
    });
    let on = stored_bool(&db, CONNECTION_THEMES_KEY).await;
    let connections = theme::themes::Assigned::of(on, rows).with_distros(distros);
    ThemesRead {
        state,
        rules,
        connections,
    }
}

/// Whether the setting `key` changes what the themes draw: a mode's theme, a colour of RC-100-43
/// (an import writes them), the rules by file type (one of [`COLOUR_KEYS`]), the connections'
/// themes switched on or off (RC-100-51), the WSL distributions' themes (RC-100-56).
pub fn concerns(key: &str) -> bool {
    key == THEME_LIGHT_KEY
        || key == THEME_DARK_KEY
        || key == CONNECTION_THEMES_KEY
        || key == WSL_THEMES_KEY
        || COLOUR_KEYS.contains(&key)
}

/// An import whose name an own theme has: the theme read and the one there.
#[derive(Debug, Clone)]
pub struct Conflict {
    imported: ImportedTheme,
    existing: Theme,
}

/// What the person answers to an import's name taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConflictChoice {
    Replace,
    Rename,
    Cancel,
}

/// The tab's state while the dialog is open.
#[derive(Debug, Default)]
pub struct ThemesPage {
    /// The themes as last read; `None` until then.
    state: Option<ThemesState>,
    /// The theme marked in the list.
    selected: Option<String>,
    /// The new name typed while the marked theme is renamed.
    renaming: Option<String>,
    /// The file Import reads and Export writes.
    file: String,
    conflict: Option<Box<Conflict>>,
    /// The last outcome: a text, and whether it is an error.
    note: Option<(String, bool)>,
    /// A save, a delete or a file runs; the buttons wait.
    busy: bool,
    editor: Option<editor::Editor>,
    /// The WSL distributions the drive bar found, for the section of their themes (RC-100-56).
    distros: Vec<String>,
    /// The context menu of a theme's row (RC-110-09).
    menu: Option<menu::ThemeMenu>,
    /// The question before a delete or an export over a file (RC-130-55).
    question: Option<question::Question>,
    /// The connections' themes as last read, for what that question says.
    assigned: theme::themes::Assigned,
}

impl ThemesPage {
    /// The theme marked in the list, as last read.
    fn marked(&self) -> Option<&Theme> {
        let state = self.state.as_ref()?;
        state.theme(self.selected.as_deref()?)
    }

    /// Closes the row's context menu and the open question: the dialog turned to another page or
    /// tab.
    pub(super) fn turned(&mut self) {
        self.menu = None;
        self.question = None;
    }

    /// Whether a mode draws with the theme `id`.
    fn chosen(&self, id: &str) -> bool {
        self.state
            .as_ref()
            .is_some_and(|state| state.chosen.iter().any(|chosen| chosen == id))
    }
}

/// What came of a `theme` command the tab sent.
#[derive(Debug, Clone)]
pub struct Answer {
    pub result: Result<Box<ThemesOutcome>, &'static str>,
    /// The note on success.
    pub note: String,
    /// The theme saved, to open in the editor under the id it got.
    pub edit: Option<Box<Theme>>,
    /// The editor saved: it closes on success.
    pub close_editor: bool,
}

#[derive(Debug, Clone)]
pub enum ThemesMsg {
    /// The themes and the rules, read at the start and after a change.
    Read(Box<ThemesRead>),
    /// A theme marked in the list.
    Choose(String),
    New,
    Duplicate,
    Edit,
    /// The question before the marked theme is deleted.
    Delete,
    Rename,
    RenameText(String),
    RenameDone,
    RenameCancel,
    /// The file field typed or browsed.
    File(String),
    Import,
    Export,
    /// The file read and checked; the error's code otherwise.
    Imported(Result<Box<ImportedTheme>, &'static str>),
    /// What became of the export.
    Exported(file::Exported),
    /// The answer to the question before a delete or an export over a file (RC-130-55).
    Question(question::Reply),
    Conflict(ConflictChoice),
    Answered(Box<Answer>),
    Editor(EditorMsg),
    /// The context menu of a theme's row (RC-110-09).
    Menu(menu::MenuMsg),
}

/// The message of the tab.
pub(super) fn page_message(message: ThemesMsg) -> Message {
    wrap(SettingsMessage::Themes(message))
}

impl App {
    /// Reads the themes and the rules (RC-100-50): at the start, after a change of one of them
    /// and when the dialog opens.
    pub(in crate::app) fn themes_task(&self) -> Task<Message> {
        let Some(db) = self.db.clone() else {
            return Task::none();
        };
        Task::perform(read(db), |read| {
            page_message(ThemesMsg::Read(Box::new(read)))
        })
    }

    /// The themes read: the window draws with them, the terminals take their colours, the tab
    /// lists them.
    fn themes_read(&mut self, read: ThemesRead) -> Vec<Effect> {
        theme::themes::set_state(&read.state);
        theme::themes::set_assigned(read.connections.clone());
        theme::colour_rules::set_rules(&read.rules);
        self.restyle_terminals();
        let distros: Vec<String> = self
            .drive_bar
            .drives
            .iter()
            .filter(|drive| drive.kind == rc_engine::DriveKind::Wsl)
            .map(|drive| drive.label.clone())
            .collect();
        if let Some(page) = self.settings.as_mut().map(|dialog| &mut dialog.themes) {
            let dark = self.dark;
            page.distros = distros;
            // The menu's entries are of the themes before.
            page.menu = None;
            page.assigned = read.connections;
            question::relisted(page, &read.state);
            let keep = page
                .selected
                .as_ref()
                .is_some_and(|id| read.state.theme(id).is_some());
            if !keep {
                page.selected = Some(read.state.chosen[usize::from(dark)].clone());
            }
            page.state = Some(read.state);
        }
        Vec::new()
    }

    /// A message of the Themes tab.
    pub(super) fn themes_message(&mut self, message: ThemesMsg) -> Vec<Effect> {
        match message {
            ThemesMsg::Read(read) => self.themes_read(*read),
            ThemesMsg::Editor(message) => self.theme_editor_message(message),
            ThemesMsg::Answered(answer) => self.themes_answered(*answer),
            ThemesMsg::Menu(message) => self.theme_menu_message(message),
            other => self.themes_action(other),
        }
    }
}

#[cfg(test)]
#[path = "themes_page_tests.rs"]
mod tests;
