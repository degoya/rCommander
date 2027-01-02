//! The history list as Total Commander 11 shows it (RC-100-92): Alt+Down lists the tab's folders,
//! newest first, and below them the most visited folders with their visit counts; typing filters
//! both by part of the path (`*` and `?` as the quick filter takes them). rCubes' menu takes the
//! keys: Backspace takes the last character back, and Escape empties the search before it closes
//! the list. What it shows then is said here, as pure data.

use rc_engine::{FrequentFolder, quick_search::NameMatch, shown_path};

use super::popup::{Popup, PopupAction, PopupRow, row};
use crate::i18n::t;

/// The history `popup` with the most visited folders `frequent` below a heading.
pub fn with_frequent(mut popup: Popup, frequent: &[FrequentFolder]) -> Popup {
    if !frequent.is_empty() {
        popup
            .rows
            .push(row(t!("history.frequent").to_owned(), 0, None));
        let rows = frequent.iter().enumerate().map(|(index, folder)| PopupRow {
            detail: folder.visits.to_string(),
            ..row(
                shown_path(&folder.path).display().to_string(),
                0,
                Some(PopupAction::OpenFrequent(index)),
            )
        });
        popup.rows.extend(rows);
    }
    popup
}

impl Popup {
    /// The rows that what was typed matches, a heading with a matching row after it; every row
    /// while nothing is typed.
    pub fn shown(&self) -> Vec<&PopupRow> {
        let Some(matcher) = NameMatch::filter(&self.typed) else {
            return self.rows.iter().collect();
        };
        let mut rows: Vec<&PopupRow> = Vec::new();
        let mut heading: Option<&PopupRow> = None;
        for row in &self.rows {
            if row.action.is_none() {
                heading = Some(row);
            } else if matcher.matches(&row.label) {
                rows.extend(heading.take());
                rows.push(row);
            }
        }
        rows
    }
}

#[cfg(test)]
#[path = "history_search_tests.rs"]
mod tests;
