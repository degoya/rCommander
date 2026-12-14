use rc_engine::{Command, FavoritesSection};

use super::{Action, add_rows};

#[test]
fn no_section_has_a_row_while_the_column_is_not_in_sections() {
    let mut entries = Vec::new();
    add_rows(&mut entries, false);
    assert!(entries.is_empty());
}

#[test]
fn every_section_has_a_row_that_folds_it_and_one_that_moves_it_to_the_end() {
    let mut entries = Vec::new();
    add_rows(&mut entries, true);
    assert_eq!(entries.len(), 8);
    let run = |name: &str| {
        entries
            .iter()
            .find(|entry| entry.name == name)
            .map(|entry| entry.action.clone())
    };
    assert_eq!(
        run("favorites_fold:shares"),
        Some(Action::Run(Box::new(Command::FavoritesFold {
            section: FavoritesSection::Shares,
            folded: None,
        })))
    );
    assert_eq!(
        run("favorites_move_end:devices"),
        Some(Action::Run(Box::new(Command::FavoritesMove {
            section: FavoritesSection::Devices,
            before: None,
        })))
    );
    let labels: Vec<&str> = entries.iter().map(|entry| entry.label.as_str()).collect();
    assert!(
        labels.contains(&"Fold or unfold section: Favorites"),
        "{labels:?}"
    );
    assert!(
        labels.contains(&"Move section to the end: Connections"),
        "{labels:?}"
    );
    let mut sorted = labels.clone();
    sorted.sort_by_key(|label| label.to_lowercase());
    assert_eq!(labels, sorted);
}
