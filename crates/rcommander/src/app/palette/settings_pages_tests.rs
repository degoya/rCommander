use std::collections::HashSet;

use rcubes::palette::Event;

use super::add_rows;
use crate::app::{
    Message,
    harness::Harness,
    palette::{Action, Palette, PaletteMsg, Surface},
    settings::{Page, SettingsMessage, Tab, tabs},
};

/// Every page and tab has exactly one row, About the one it had, and running it lands there
/// whichever tab the page showed before.
#[tokio::test]
async fn every_page_and_tab_has_one_row_that_opens_it() {
    let (_root, mut harness) = Harness::temp_with_db().await;
    crate::app::scan::known::set_on(true);
    let mut rows = Vec::new();
    add_rows(&mut rows);
    let names: HashSet<_> = rows.iter().map(|row| row.name.clone()).collect();
    let labels: HashSet<_> = rows.iter().map(|row| row.label.clone()).collect();
    assert_eq!((names.len(), labels.len()), (rows.len(), rows.len()));

    let places: Vec<(Page, Option<Tab>)> = Page::ALL
        .into_iter()
        .filter(|page| *page != Page::About)
        .flat_map(|page| match tabs::of(page) {
            tabs if tabs.is_empty() => vec![(page, None)],
            tabs => tabs.into_iter().map(|tab| (page, Some(tab))).collect(),
        })
        .collect();
    assert_eq!(rows.len(), places.len());

    for (page, tab) in places {
        if let Some(other) = tabs::of(page).into_iter().find(|other| Some(*other) != tab) {
            harness.app.settings_tabs.choose(other);
        }
        harness.press("Ctrl+Shift+P").await;
        let wanted = Action::Open(tab.map_or(Surface::SettingsPage(page), Surface::SettingsTab));
        let palette = harness.app.palette.as_ref().expect("open");
        let at: Vec<usize> = (0..palette.shown.len())
            .filter(|at| palette.action(*at).as_ref() == Some(&wanted))
            .collect();
        assert_eq!(at.len(), 1, "{page:?} {tab:?}");
        harness
            .send(Message::Palette(PaletteMsg::Find(Event::Pick(at[0]))))
            .await;
        let dialog = harness.app.settings.as_ref().expect("the settings");
        assert_eq!(dialog.page(), page);
        if let Some(tab) = tab {
            assert_eq!(harness.app.settings_tabs.chosen(page), Some(tab));
        }
        harness
            .send(Message::Settings(SettingsMessage::Cancel))
            .await;
    }
}

/// The rows stand behind all others: with nothing typed, and where a word finds both.
#[tokio::test]
async fn the_rows_stand_behind_the_commands() {
    let (_root, mut harness) = Harness::temp_with_db().await;
    harness.press("Ctrl+Shift+P").await;
    let behind = |palette: &Palette| {
        let mine: Vec<bool> = palette
            .shown
            .iter()
            .filter_map(|index| palette.entry(*index))
            .map(|entry| entry.name.starts_with("settings_"))
            .collect();
        assert!(mine.contains(&true) && mine.contains(&false));
        assert!(mine.is_sorted(), "commands first");
    };
    behind(harness.app.palette.as_ref().expect("open"));
    let query = |text: &str| Message::Palette(PaletteMsg::Find(Event::Typed(text.to_owned())));
    harness.send(query("settings")).await;
    behind(harness.app.palette.as_ref().expect("open"));
    harness.send(query("about")).await;
    let palette = harness.app.palette.as_ref().expect("open");
    let entry = palette.shown.first().and_then(|at| palette.entry(*at));
    assert_eq!(entry.map(|entry| entry.name.as_str()), Some("about"));
}
