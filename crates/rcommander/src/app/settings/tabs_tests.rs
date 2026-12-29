use rc_engine::{
    SETTINGS,
    settings::{KEYMAP_KEY, setting},
};

use super::{PAGES, Tab, Tabs, here, here_on, load, name, of, page_of, place, rows, store::write};
use crate::app::{
    Effect, Message,
    field_walk::ring_settings_tests::settings_open,
    harness::Harness,
    palette::menu_bar,
    settings::{Page, SettingsMessage, view::dialog_page},
};

/// Every schema row is on exactly one page and, where the page has tabs, under exactly one of
/// them; every key a tab names is a row of its page; no tab is empty (RC-120-71).
#[test]
fn every_row_is_under_exactly_one_tab_of_its_page() {
    let mut drawn = Vec::new();
    for page in Page::ALL {
        let tabs: Vec<Option<Tab>> = match of(page) {
            tabs if tabs.is_empty() => vec![None],
            tabs => tabs.into_iter().map(Some).collect(),
        };
        for tab in tabs {
            let rows = rows(page, tab);
            let table = tab == Some(Tab::Shortcuts);
            assert_eq!(tab.is_some() && rows.is_empty(), table, "{tab:?}");
            for spec in rows {
                assert_eq!(dialog_page(spec.page), page, "{}", spec.key);
                assert_eq!(place(spec.key), Some((page, tab)), "{}", spec.key);
                drawn.push(spec.key);
            }
        }
    }
    drawn.push(KEYMAP_KEY);
    drawn.sort_unstable();
    let mut all: Vec<&str> = SETTINGS.iter().map(|spec| spec.key).collect();
    all.sort_unstable();
    assert_eq!(drawn, all, "every setting once");
    for (_, groups) in PAGES {
        for key in groups.iter().flat_map(|(_, keys)| *keys) {
            assert!(setting(key).is_some(), "{key} is no setting");
        }
    }
    assert_eq!(
        place(KEYMAP_KEY),
        Some((Page::Keyboard, Some(Tab::Shortcuts)))
    );
}

/// The settings before the pages were split into tabs are the settings after it: none lost, none
/// renamed. A new setting is added here when it comes.
#[test]
fn the_settings_are_those_from_before_the_tabs() {
    let before: Vec<&str> = include_str!("tabs/keys_before.txt").lines().collect();
    for key in &before {
        assert!(setting(key).is_some(), "{key} is gone");
    }
    assert_eq!(before.len(), 249);
}

/// Each page keeps its own tab; a page without tabs has none and shows every row.
#[test]
fn each_page_keeps_its_own_tab() {
    let mut tabs = Tabs::default();
    assert_eq!(tabs.chosen(Page::Plugins), Some(Tab::Installed));
    assert_eq!(tabs.chosen(Page::Appearance), Some(Tab::Window));
    assert_eq!(tabs.chosen(Page::Vault), None);
    assert!(of(Page::Vault).is_empty());
    tabs.choose(Tab::Thumbnails);
    tabs.choose(Tab::PluginSettings);
    assert_eq!(tabs.chosen(Page::FileLists), Some(Tab::Thumbnails));
    assert_eq!(tabs.chosen(Page::Plugins), Some(Tab::PluginSettings));
    tabs.turn(Page::FileLists, false);
    assert_eq!(tabs.chosen(Page::FileLists), Some(Tab::Rows), "round");
    tabs.turn(Page::Vault, false);
    assert_eq!(tabs.chosen(Page::Plugins), Some(Tab::PluginSettings));
    tabs.first(Page::Plugins);
    assert_eq!(tabs.chosen(Page::Plugins), Some(Tab::Installed));
}

fn chosen(harness: &Harness, page: Page) -> Option<Tab> {
    harness.app.settings_tabs.chosen(page)
}

/// Ctrl+Tab and Ctrl+Shift+Tab turn the tabs of the page shown; the tab chosen outlives the
/// window for the session.
#[tokio::test]
async fn ctrl_tab_turns_the_tabs_and_the_choice_outlives_the_window() {
    let (_root, mut harness) = Harness::temp_with_db().await;
    harness.send(Message::Settings(SettingsMessage::Open)).await;
    harness
        .send(Message::Settings(SettingsMessage::Page(Page::Appearance)))
        .await;
    harness.press("Ctrl+Tab").await;
    assert_eq!(chosen(&harness, Page::Appearance), Some(Tab::Bars));
    harness.press("Ctrl+Shift+Tab").await;
    harness.press("Ctrl+Shift+Tab").await;
    assert_eq!(
        chosen(&harness, Page::Appearance),
        Some(Tab::Themes),
        "back round from the first to the last"
    );
    harness
        .send(Message::Settings(SettingsMessage::Page(Page::Plugins)))
        .await;
    harness
        .send(Message::Settings(SettingsMessage::Tab(Tab::PluginSettings)))
        .await;
    harness.press("Escape").await;
    assert!(harness.app.settings.is_none());
    harness.send(Message::Settings(SettingsMessage::Open)).await;
    assert_eq!(chosen(&harness, Page::Plugins), Some(Tab::PluginSettings));
    assert_eq!(chosen(&harness, Page::Appearance), Some(Tab::Themes));
}

/// The tabs come back with the next start, a tab chosen before they were read stays, and a name
/// that is no tab any more is passed over.
#[tokio::test]
async fn the_tabs_come_back_with_the_next_start() {
    let (_root, mut harness) = settings_open().await;
    let db = harness.app.db.clone().expect("the database");
    for tab in [Tab::Refresh, Tab::Queue, Tab::Rows] {
        let effects = harness
            .app
            .apply(Message::Settings(SettingsMessage::Tab(tab)));
        assert!(
            matches!(effects[..], [Effect::Task(_)]),
            "{tab:?} is stored"
        );
        // The task's work, which the harness does not run, and its answer.
        write(db.clone(), harness.app.settings_tabs.stored()).await;
        harness
            .send(Message::Settings(SettingsMessage::TabsStored))
            .await;
    }
    let mut stored = load(&db).await.expect("stored");
    stored.insert("mcp_server".into(), "gone".into());
    let mut next = Tabs::default();
    next.choose(Tab::Copying);
    next.adopt(Some(&stored));
    assert_eq!(next.chosen(Page::Folders), Some(Tab::Refresh));
    assert_eq!(next.chosen(Page::Transfers), Some(Tab::Copying));
    assert_eq!(next.chosen(Page::FileLists), Some(Tab::Rows));
    assert_eq!(next.chosen(Page::Mcp), Some(Tab::McpServer));
}

/// The menu bar's style and Explorer's thumbnails are rows on Windows only, where they choose
/// anything; every other row everywhere (RC-100-66, RC-100-89).
#[test]
fn two_rows_are_drawn_on_windows_only() {
    for key in ["appearance.menu_bar_style", "thumbnails.explorer"] {
        assert!(here_on(key, true));
        assert!(!here_on(key, false));
        assert_eq!(here(key), cfg!(windows));
    }
    // ClamAV is asked on Linux and macOS alone (RC-130-63).
    assert!(here_on("scan.clamd_address", false));
    assert!(!here_on("scan.clamd_address", true));
    assert!(here_on("scan.enabled", true));
    assert!(here_on("appearance.menu_bar", false));
    assert!(here_on("thumbnails.size", false));
}

/// Every place that opens the settings opens exactly its page and tab, whichever tab the page
/// showed before (RC-120-71): the menu bar's entries, the button bar's "Other size", the views'
/// "Configure...", "Add key..." of a workspace and of an own command (`OpenTab(Shortcuts)`).
#[tokio::test]
async fn every_jump_opens_exactly_its_tab() {
    let (_root, mut harness) = Harness::temp_with_db().await;
    let last = |harness: &mut Harness| {
        for page in Page::ALL {
            if let Some(tab) = of(page).last() {
                harness.app.settings_tabs.choose(*tab);
            }
        }
    };
    let pages: Vec<Page> = menu_bar::MENUS
        .iter()
        .flat_map(|menu| menu_bar::Slot::all(menu.slots))
        .filter_map(|slot| match slot {
            menu_bar::Slot::Dialog(_, menu_bar::Dialog::Page(page)) => Some(page),
            _ => None,
        })
        .collect();
    assert!(
        pages.contains(&Page::Plugins) && pages.contains(&Page::Mcp),
        "{pages:?}"
    );
    for page in pages {
        last(&mut harness);
        harness
            .send(Message::Settings(SettingsMessage::OpenPage(page)))
            .await;
        let dialog = harness.app.settings.as_ref().expect("the settings");
        assert_eq!(dialog.page(), page);
        assert_eq!(
            chosen(&harness, page),
            of(page).first().copied(),
            "{page:?}"
        );
    }
    last(&mut harness);
    harness.app.configure_columns();
    let dialog = harness.app.settings.as_ref().expect("the settings");
    assert_eq!(dialog.page(), Page::FileLists);
    assert_eq!(chosen(&harness, Page::FileLists), Some(Tab::Columns));
    for tab in Page::ALL.into_iter().flat_map(of) {
        last(&mut harness);
        harness
            .send(Message::Settings(SettingsMessage::OpenTab(tab)))
            .await;
        let page = page_of(tab);
        let dialog = harness.app.settings.as_ref().expect("the settings");
        assert_eq!(dialog.page(), page, "{}", name(tab));
        assert_eq!(chosen(&harness, page), Some(tab), "{}", name(tab));
    }
}
