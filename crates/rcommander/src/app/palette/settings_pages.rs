//! The settings' pages and tabs in the command palette (RC-120-79): a row per tab of a page with
//! tabs, "Settings: Appearance > Bars", and one per page without, made from the dialog's own lists
//! (`Page::ALL`, `tabs::of`). They stand after every other row, so that neither the open palette
//! nor a word typed shows them before the rows of commands. The About page has its row already.

use super::{Action, Entry, Surface};
use crate::{
    app::{
        scan,
        settings::{Page, Tab, place_of, tabs},
    },
    i18n::t,
};

/// The name of a place's row, which no `keys.` key has.
fn row_name(page: Page, tab: Option<Tab>) -> String {
    match tab {
        Some(tab) => format!("settings_tab:{}", tabs::name(tab)),
        None => format!("settings_page:{page:?}"),
    }
}

/// The rows behind `entries`, in the dialog's order; called last, as the other rows are sorted.
pub fn add_rows(entries: &mut Vec<Entry>) {
    for page in Page::ALL.into_iter().filter(|page| *page != Page::About) {
        let tabs = tabs::of(page);
        if tabs.is_empty() {
            entries.push(row(page, None));
        }
        // The settings alone show a virus check that is switched off (RC-130-64).
        let tabs = tabs
            .into_iter()
            .filter(|tab| *tab != Tab::VirusCheck || scan::known::on());
        entries.extend(tabs.map(|tab| row(page, Some(tab))));
    }
}

fn row(page: Page, tab: Option<Tab>) -> Entry {
    Entry {
        name: row_name(page, tab),
        label: t!("palette.settings", place = place_of(page, tab)),
        keys: String::new(),
        chords: String::new(),
        action: Action::Open(tab.map_or(Surface::SettingsPage(page), Surface::SettingsTab)),
        current: false,
    }
}

#[cfg(test)]
#[path = "settings_pages_tests.rs"]
mod tests;
