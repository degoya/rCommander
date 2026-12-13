use rc_db::Db;
use rc_engine::{EngineEvent, FavoritesSection};

use super::{Grab, Mark, Memory, store};
use crate::app::{
    Effect, Message,
    drive_bar::{
        DriveMessage,
        arrangement::{Arrangement, Change, SectionId, load, save},
        favorites::{FavoritesMessage, Wanted},
    },
    harness::Harness,
};

fn send(message: FavoritesMessage) -> Message {
    Message::Drive(DriveMessage::Favorites(message))
}

/// A harness with the column in sections, and no database.
async fn sectioned() -> (tempfile::TempDir, Harness) {
    let (root, mut harness) = Harness::temp().await;
    let wanted = Wanted {
        places: false,
        sections: true,
    };
    harness.send(send(FavoritesMessage::Read(wanted))).await;
    (root, harness)
}

/// `harness` with the favorites column standing: wanted, in a row wide enough.
fn show_column(harness: &mut Harness) {
    harness.app.viewers.dock.wanted.favorites = true;
    harness.app.viewers.dock.width = 4000.0;
    assert!(harness.app.dock_shown().favorites);
}

/// A sectioned harness whose window stores to a database of its own.
async fn storing() -> (tempfile::TempDir, Harness, Db) {
    let (root, mut harness) = sectioned().await;
    let db = Db::open_in_memory().await.expect("db");
    harness.app.db = Some(db.clone());
    (root, harness, db)
}

async fn press(harness: &mut Harness, id: SectionId) -> u64 {
    harness.send(send(FavoritesMessage::HeadPress(id))).await;
    harness.app.drive_bar.favorites.turns
}

fn is_open(harness: &Harness, id: SectionId) -> bool {
    harness.app.drive_bar.favorites.arrangement.is_open(id)
}

fn order(harness: &Harness) -> Vec<SectionId> {
    harness.app.drive_bar.favorites.arrangement.order().to_vec()
}

fn tasks(effects: &[Effect]) -> usize {
    effects
        .iter()
        .filter(|effect| matches!(effect, Effect::Task(_)))
        .count()
}

#[tokio::test]
async fn a_short_click_on_a_heading_folds_the_section_and_a_second_unfolds_it() {
    let (_root, mut harness) = sectioned().await;
    for folded in [true, false] {
        press(&mut harness, SectionId::Shares).await;
        harness.send(send(FavoritesMessage::HeadReleased)).await;
        assert_eq!(!is_open(&harness, SectionId::Shares), folded);
    }
}

#[tokio::test]
async fn a_click_that_ends_beside_its_heading_folds_nothing() {
    let (_root, mut harness) = sectioned().await;
    press(&mut harness, SectionId::Shares).await;
    harness
        .send(send(FavoritesMessage::HeadLeft(SectionId::Shares)))
        .await;
    harness.send(send(FavoritesMessage::HeadReleased)).await;
    assert!(is_open(&harness, SectionId::Shares));
}

#[tokio::test]
async fn a_heading_lifts_only_when_its_own_press_is_held() {
    let (_root, mut harness) = sectioned().await;
    let turn = press(&mut harness, SectionId::Devices).await;
    let held = |turn| send(FavoritesMessage::HeadHeld(SectionId::Devices, turn));
    harness.send(held(turn - 1)).await;
    assert_eq!(
        harness.app.drive_bar.favorites.grab,
        Grab::Pressed {
            id: SectionId::Devices,
            turn
        }
    );
    harness.send(held(turn)).await;
    assert_eq!(
        harness.app.drive_bar.favorites.grab,
        Grab::Dragging {
            id: SectionId::Devices
        }
    );
}

#[tokio::test]
async fn a_press_that_leaves_its_heading_still_lifts_when_the_hold_runs_out() {
    let (_root, mut harness) = sectioned().await;
    let turn = press(&mut harness, SectionId::Favorites).await;
    for message in [
        FavoritesMessage::HeadLeft(SectionId::Favorites),
        FavoritesMessage::HeadHeld(SectionId::Favorites, turn),
        FavoritesMessage::HeadOver(SectionId::Devices),
        FavoritesMessage::HeadReleased,
    ] {
        harness.send(send(message)).await;
    }
    assert_eq!(
        order(&harness)[..2],
        [SectionId::Devices, SectionId::Favorites]
    );
}

#[tokio::test]
async fn a_hold_whose_button_came_up_lifts_nothing() {
    let (_root, mut harness) = sectioned().await;
    let turn = press(&mut harness, SectionId::Devices).await;
    harness.send(send(FavoritesMessage::HeadReleased)).await;
    harness
        .send(send(FavoritesMessage::HeadHeld(SectionId::Devices, turn)))
        .await;
    assert_eq!(harness.app.drive_bar.favorites.grab, Grab::Idle);
}

#[tokio::test]
async fn a_held_heading_dropped_on_another_takes_its_place_and_a_click_moved_nothing() {
    let (_root, mut harness) = sectioned().await;
    let turn = press(&mut harness, SectionId::Favorites).await;
    harness
        .send(send(FavoritesMessage::HeadHeld(SectionId::Favorites, turn)))
        .await;
    harness
        .send(send(FavoritesMessage::HeadOver(SectionId::Devices)))
        .await;
    let mark = |harness: &Harness, id| harness.app.drive_bar.favorites.mark(id);
    assert_eq!(mark(&harness, SectionId::Favorites), Mark::Lifted);
    assert_eq!(mark(&harness, SectionId::Devices), Mark::Target);
    assert_eq!(mark(&harness, SectionId::Shares), Mark::Plain);
    harness.send(send(FavoritesMessage::HeadReleased)).await;
    assert_eq!(
        order(&harness)[..2],
        [SectionId::Devices, SectionId::Favorites]
    );
    assert_eq!(harness.app.drive_bar.favorites.grab, Grab::Idle);
    assert!(is_open(&harness, SectionId::Favorites), "no fold");
}

#[tokio::test]
async fn a_drop_outside_the_headings_leaves_the_order() {
    let (_root, mut harness) = sectioned().await;
    let turn = press(&mut harness, SectionId::Favorites).await;
    for message in [
        FavoritesMessage::HeadHeld(SectionId::Favorites, turn),
        FavoritesMessage::HeadLeft(SectionId::Favorites),
        FavoritesMessage::HeadReleased,
    ] {
        harness.send(send(message)).await;
    }
    assert_eq!(order(&harness), SectionId::ALL);
}

#[tokio::test]
async fn the_pointer_leaving_the_window_drops_a_held_heading_without_moving_it() {
    let (_root, mut harness) = sectioned().await;
    let turn = press(&mut harness, SectionId::Favorites).await;
    for message in [
        FavoritesMessage::HeadHeld(SectionId::Favorites, turn),
        FavoritesMessage::HeadOver(SectionId::Devices),
        FavoritesMessage::HeadCancel,
    ] {
        harness.send(send(message)).await;
    }
    assert_eq!(harness.app.drive_bar.favorites.grab, Grab::Idle);
    assert!(
        harness
            .app
            .apply(send(FavoritesMessage::HeadReleased))
            .is_empty()
    );
    assert_eq!(order(&harness), SectionId::ALL);
}

fn fold(section: FavoritesSection, folded: Option<bool>) -> Message {
    Message::Engine(EngineEvent::FavoritesFold { section, folded })
}

fn move_to(section: FavoritesSection, before: Option<FavoritesSection>) -> Message {
    Message::Engine(EngineEvent::FavoritesMove { section, before })
}

#[tokio::test]
async fn the_fold_command_folds_unfolds_or_turns_over_as_a_click_does() {
    let (_root, mut harness) = sectioned().await;
    harness
        .app
        .apply(fold(FavoritesSection::Shares, Some(true)));
    assert!(!is_open(&harness, SectionId::Shares));
    harness.app.apply(fold(FavoritesSection::Shares, None));
    assert!(is_open(&harness, SectionId::Shares), "turned over");
    harness
        .app
        .apply(fold(FavoritesSection::Devices, Some(true)));
    harness
        .app
        .apply(fold(FavoritesSection::Devices, Some(false)));
    assert!(is_open(&harness, SectionId::Devices));
}

#[tokio::test]
async fn the_move_command_puts_a_section_before_another_or_last() {
    let (_root, mut harness) = sectioned().await;
    harness.app.apply(move_to(
        FavoritesSection::Shares,
        Some(FavoritesSection::Devices),
    ));
    assert_eq!(
        order(&harness),
        [
            SectionId::Favorites,
            SectionId::Shares,
            SectionId::Devices,
            SectionId::Connections
        ]
    );
    harness
        .app
        .apply(move_to(FavoritesSection::Favorites, None));
    assert_eq!(
        order(&harness),
        [
            SectionId::Shares,
            SectionId::Devices,
            SectionId::Connections,
            SectionId::Favorites
        ]
    );
}

#[tokio::test]
async fn the_section_commands_change_nothing_while_the_column_is_not_in_sections() {
    let (_root, mut harness) = Harness::temp().await;
    harness.app.db = Some(Db::open_in_memory().await.expect("db"));
    for message in [
        fold(FavoritesSection::Shares, Some(true)),
        move_to(FavoritesSection::Shares, None),
    ] {
        assert!(harness.app.apply(message).is_empty());
    }
    assert_eq!(
        harness.app.drive_bar.favorites.arrangement,
        Arrangement::default()
    );
    assert_eq!(harness.app.drive_bar.favorites.memory, Memory::Unread);
}

#[tokio::test]
async fn nothing_of_the_arrangement_is_read_while_the_column_is_hidden_or_the_sections_are_off() {
    let (_root, mut harness, _db) = storing().await;
    harness.app.places_wanted(true);
    assert!(!harness.app.dock_shown().favorites, "the column is hidden");
    assert!(harness.app.arrangement_wanted().is_none());
    drop(harness.app.favorites_sync(true));
    assert_eq!(harness.app.drive_bar.favorites.memory, Memory::Unread);
    show_column(&mut harness);
    assert!(harness.app.arrangement_wanted().is_some(), "one read");
    assert_eq!(harness.app.drive_bar.favorites.memory, Memory::Reading);
    assert!(harness.app.arrangement_wanted().is_none(), "read once");
    let (_other, mut off) = Harness::temp().await;
    off.app.db = Some(Db::open_in_memory().await.expect("db"));
    show_column(&mut off);
    drop(off.app.favorites_sync(true));
    assert_eq!(off.app.drive_bar.favorites.memory, Memory::Unread);
}

#[tokio::test]
async fn the_arrangement_is_read_once_after_the_first_key_or_click_and_only_with_the_column_shown()
{
    let (_root, mut harness, _db) = storing().await;
    show_column(&mut harness);
    drop(harness.app.favorites_sync(false));
    assert_eq!(
        harness.app.drive_bar.favorites.memory,
        Memory::Unread,
        "nothing before the first key or click"
    );
    harness.app.viewers.dock.wanted.favorites = false;
    drop(harness.app.favorites_sync(true));
    assert_eq!(
        harness.app.drive_bar.favorites.memory,
        Memory::Unread,
        "nothing while the column is hidden"
    );
    harness.app.viewers.dock.wanted.favorites = true;
    drop(harness.app.favorites_sync(false));
    assert_eq!(harness.app.drive_bar.favorites.memory, Memory::Reading);
    assert!(harness.app.arrangement_wanted().is_none(), "once");
}

#[tokio::test]
async fn a_change_before_the_stored_arrangement_came_shows_at_once_and_is_made_again_on_it() {
    let (_root, mut harness, db) = storing().await;
    let mut stored = Arrangement::default();
    stored.apply(Change::Fold(SectionId::Devices, Some(true)));
    save(&db, &stored).await.expect("saved");
    let first = harness
        .app
        .apply(fold(FavoritesSection::Shares, Some(true)));
    assert_eq!(tasks(&first), 1, "asks for the stored arrangement");
    assert_eq!(harness.app.drive_bar.favorites.memory, Memory::Reading);
    assert!(!is_open(&harness, SectionId::Shares), "shown at once");
    let second = harness.app.apply(move_to(FavoritesSection::Shares, None));
    assert!(second.is_empty(), "the read is on its way");
    let read = load(&db).await;
    let after = harness.app.apply(send(FavoritesMessage::Arranged(read)));
    assert_eq!(tasks(&after), 1, "the result is stored");
    assert_eq!(harness.app.drive_bar.favorites.memory, Memory::Read);
    assert!(!is_open(&harness, SectionId::Devices), "what was stored");
    assert!(!is_open(&harness, SectionId::Shares), "what was done");
    assert_eq!(order(&harness)[3], SectionId::Shares);
}

#[tokio::test]
async fn a_read_that_failed_is_not_an_empty_arrangement_and_the_next_change_reads_again() {
    let (_root, mut harness, db) = storing().await;
    db.clone().close().await;
    assert_eq!(load(&db).await, None);
    show_column(&mut harness);
    harness.app.places_wanted(true);
    drop(harness.app.favorites_sync(false));
    let failed = harness.app.apply(send(FavoritesMessage::Arranged(None)));
    assert!(failed.is_empty(), "nothing is written");
    assert_eq!(harness.app.drive_bar.favorites.memory, Memory::Failed);
    let again = harness
        .app
        .apply(fold(FavoritesSection::Shares, Some(true)));
    assert_eq!(tasks(&again), 1, "a read, and no write");
    assert_eq!(harness.app.drive_bar.favorites.memory, Memory::Reading);
    assert!(!is_open(&harness, SectionId::Shares));
}

#[tokio::test]
async fn a_change_after_the_read_is_stored_and_comes_back() {
    let (_root, mut harness, db) = storing().await;
    harness.app.apply(send(FavoritesMessage::Arranged(Some(
        Arrangement::default(),
    ))));
    assert_eq!(harness.app.drive_bar.favorites.memory, Memory::Read);
    let folded = harness
        .app
        .apply(fold(FavoritesSection::Shares, Some(true)));
    assert_eq!(tasks(&folded), 1, "a fold is stored");
    harness.app.apply(send(FavoritesMessage::Stored));
    let moved = harness
        .app
        .apply(move_to(FavoritesSection::Favorites, None));
    assert_eq!(tasks(&moved), 1, "a move is stored");
    harness.app.apply(send(FavoritesMessage::Stored));
    let nothing = harness
        .app
        .apply(move_to(FavoritesSection::Favorites, None));
    assert!(nothing.is_empty(), "last already: nothing to write");
    let arrangement = harness.app.drive_bar.favorites.arrangement.clone();
    store(db.clone(), arrangement.clone()).await;
    assert_eq!(load(&db).await, Some(arrangement));
}

#[tokio::test]
async fn a_change_the_screen_already_shows_is_still_made_on_what_comes_from_the_store() {
    let (_root, mut harness, _db) = storing().await;
    let unfold = harness
        .app
        .apply(fold(FavoritesSection::Shares, Some(false)));
    assert_eq!(tasks(&unfold), 1, "asks for the stored arrangement");
    let mut stored = Arrangement::default();
    stored.apply(Change::Fold(SectionId::Shares, Some(true)));
    harness
        .app
        .apply(send(FavoritesMessage::Arranged(Some(stored))));
    assert!(is_open(&harness, SectionId::Shares), "the unfold was kept");
}

#[tokio::test]
async fn a_click_made_before_the_read_folds_what_it_showed_open_even_if_the_store_has_it_folded() {
    let (_root, mut harness, _db) = storing().await;
    press(&mut harness, SectionId::Shares).await;
    harness.app.apply(send(FavoritesMessage::HeadReleased));
    let mut stored = Arrangement::default();
    stored.apply(Change::Fold(SectionId::Shares, Some(true)));
    harness
        .app
        .apply(send(FavoritesMessage::Arranged(Some(stored))));
    assert!(
        !is_open(&harness, SectionId::Shares),
        "it was open on screen, the click folded it: not turned over again"
    );
}

#[tokio::test]
async fn writes_do_not_overlap_and_the_last_arrangement_is_the_one_written_after() {
    let (_root, mut harness, _db) = storing().await;
    harness.app.apply(send(FavoritesMessage::Arranged(Some(
        Arrangement::default(),
    ))));
    let first = harness
        .app
        .apply(fold(FavoritesSection::Shares, Some(true)));
    assert_eq!(tasks(&first), 1);
    let second = harness
        .app
        .apply(fold(FavoritesSection::Devices, Some(true)));
    assert!(second.is_empty(), "waits for the write under way");
    let next = harness.app.apply(send(FavoritesMessage::Stored));
    assert_eq!(tasks(&next), 1, "then writes what changed meanwhile");
    assert!(harness.app.apply(send(FavoritesMessage::Stored)).is_empty());
}

#[path = "reorder_stored_tests.rs"]
mod stored;
