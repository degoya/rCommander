//! The Saved searches tab drawn (RC-130-75): its ring and that of the question, and the room its
//! texts have in the smallest window in each language.

use iced::{Size, keyboard::key::Named};
use rc_engine::search::MAX_SEARCH_NAME;

use super::*;
use crate::{
    app::{
        field_walk::probe::{Screen, harness, kinds, press_on, walk_round},
        harness::{Harness, laid_out},
        search::{self, SearchMsg, Tab},
    },
    i18n::fill_in,
    locale::Lang,
    theme::{ellipsis::estimate_width, focus::Kind, mnemonic::Label},
};

/// The find-files window at its smallest (`DialogWindow::Search`), without its padding.
const SMALLEST: Size = Size::new(
    620.0 - 2.0 * layout::DIALOG_PADDING,
    460.0 - 2.0 * layout::DIALOG_PADDING,
);

fn named(name: &str) -> SavedSearch {
    SavedSearch {
        name: name.to_owned(),
        ..SavedSearch::default()
    }
}

async fn with_searches(names: &[&str]) -> (tempfile::TempDir, Harness) {
    let (root, mut harness) = harness().await;
    harness.press("Alt+F7").await;
    harness
        .send(Message::Search(SearchMsg::Tab(Tab::Saved)))
        .await;
    let list = names.iter().map(|name| named(name)).collect();
    harness.send(wrap(SavedMsg::Listed(Ok(list)))).await;
    (root, harness)
}

fn dialog(harness: &Harness) -> &SearchDialog {
    harness.app.search.as_ref().expect("the dialog")
}

#[tokio::test]
async fn the_tab_walks_its_list_name_and_buttons() {
    let (_root, mut harness) = with_searches(&[]).await;
    let shown = search::overlay(dialog(&harness), theme::tokens(false));
    let empty = walk_round(&mut Screen::new(shown).await, "saved searches, empty");

    let list = vec![named("a"), named("b")];
    harness.send(wrap(SavedMsg::Listed(Ok(list)))).await;
    harness.send(wrap(SavedMsg::Choose(0))).await;
    let shown = search::overlay(dialog(&harness), theme::tokens(false));
    let mut screen = Screen::new(shown).await;
    let stops = walk_round(&mut screen, "saved searches");
    assert_eq!(stops.len(), empty.len() + 1, "Delete, with one chosen");
    assert!(kinds(&stops).contains(&Some(Kind::Toggle)));
    assert_eq!(screen.loose_buttons(), 1, "only the head's X");
    screen.focus(LIST_STOP_ID);
    let (down, taken) = screen.press(Named::ArrowDown);
    assert!(taken, "the list takes the arrows");
    assert!(matches!(
        down[..],
        [Message::Search(SearchMsg::Saved(SavedMsg::Walk(1)))]
    ));
    let delete = press_on(&mut screen, "Delete", Named::Enter);
    assert!(matches!(
        delete[..],
        [Message::Search(SearchMsg::Saved(SavedMsg::Delete))]
    ));
}

/// The question has the ring to itself while it is open.
#[tokio::test]
async fn the_question_walks_its_two_buttons() {
    let (_root, mut harness) = with_searches(&["mine"]).await;
    let taken = SavedMsg::Stored(Box::new(named("mine")), Err("saved_search_exists"));
    harness.send(wrap(taken)).await;
    let shown = search::overlay(dialog(&harness), theme::tokens(false));
    crate::app::field_walk::settle_probe::waits(shown, "Replace").await;
    let shown = search::overlay(dialog(&harness), theme::tokens(false));
    let mut screen = Screen::new(shown).await;
    let stops = walk_round(&mut screen, "replace a saved search");
    assert_eq!(kinds(&stops), [Some(Kind::Button), Some(Kind::Button)]);
    let replace = press_on(&mut screen, "Replace", Named::Enter);
    assert!(matches!(
        replace[..],
        [Message::Search(SearchMsg::Saved(SavedMsg::Replace(true)))]
    ));
}

/// Nothing of the tab and nothing of the question reaches over the smallest window's edge, with
/// a name as long as one may be.
#[tokio::test]
async fn it_fits_the_smallest_window() {
    let long = "W".repeat(MAX_SEARCH_NAME);
    let (_root, mut harness) = with_searches(&[&long]).await;
    harness.send(wrap(SavedMsg::Choose(0))).await;
    let tokens = theme::tokens(false);
    let node = laid_out(page(dialog(&harness), tokens), SMALLEST).await;
    let size = node.size();
    assert!(size.width <= SMALLEST.width + 0.5, "{size:?}");
    for part in node.children() {
        let bounds = part.bounds();
        assert!(
            bounds.x + bounds.width <= SMALLEST.width + 0.5,
            "{bounds:?}"
        );
    }
    let asked = laid_out(question(&named(&long), tokens), SMALLEST).await;
    let row = &asked.children()[0];
    for part in row.children() {
        let bounds = part.bounds();
        assert!(bounds.width > 0.0, "{bounds:?}");
        assert!(
            bounds.x + bounds.width <= SMALLEST.width + 0.5,
            "{bounds:?}"
        );
    }
}

/// The text `key` in `lang` as it is drawn: without the mark of its access key.
fn drawn(lang: Lang, key: &'static str) -> f32 {
    let label = fill_in(lang, key, &[]);
    estimate_width(&Label::parse(&label).text, theme::TEXT_SIZE)
}

/// Room of a button beside its label: its padding, its icon and the space after it.
const BUTTON: f32 = 60.0;

/// In every language: the tabs, the name's row and the question's row fit the smallest window with
/// room left for the name and the question's words.
#[test]
fn every_language_has_room_in_the_smallest_window() {
    for lang in [Lang::En, Lang::De, Lang::Fr, Lang::Es] {
        let width = |keys: &[&'static str], beside: f32| {
            keys.iter()
                .map(|key| drawn(lang, key) + beside)
                .sum::<f32>()
        };
        let tabs = width(
            &[
                "search.tab_general",
                "search.tab_advanced",
                "search.tab_saved",
            ],
            30.0,
        );
        assert!(tabs <= SMALLEST.width, "{lang:?}: {tabs}");
        let name = width(&["search.saved_name"], 24.0)
            + width(&["search.saved_save", "search.saved_delete"], BUTTON);
        assert!(name + 180.0 <= SMALLEST.width, "{lang:?}: {name}");
        let ask = width(&["search.saved_replace", "search.saved_keep"], BUTTON);
        assert!(ask + 240.0 <= SMALLEST.width, "{lang:?}: {ask}");
        let folders = width(&["search.saved_folders"], 40.0);
        assert!(folders <= SMALLEST.width, "{lang:?}: {folders}");
    }
}
