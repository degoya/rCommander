use iced::{Event, event::Status, window};
use rc_engine::FavoritesSection;

use super::{
    Arrangement, Change, DriveMessage, FavoritesMessage, Memory, Message, SectionId, fold, is_open,
    load, move_to, order, press, send, show_column, store, storing, tasks,
};
use crate::app::drive_bar::{arrangement::KEY, favorites::Wanted, reorder::head_event};

#[tokio::test]
async fn an_unusable_stored_value_is_replaced_by_the_next_change() {
    let (_root, mut harness, db) = storing().await;
    db.set(KEY, &"not an arrangement").await.expect("set");
    harness
        .app
        .apply(send(FavoritesMessage::Arranged(load(&db).await)));
    assert_eq!(harness.app.drive_bar.favorites.memory, Memory::Read);
    let effects = harness
        .app
        .apply(fold(FavoritesSection::Shares, Some(true)));
    assert_eq!(tasks(&effects), 1, "the change is written");
    store(
        db.clone(),
        harness.app.drive_bar.favorites.arrangement.clone(),
    )
    .await;
    let mut expected = Arrangement::default();
    expected.apply(Change::Fold(SectionId::Shares, Some(true)));
    assert_eq!(load(&db).await, Some(expected));
}

#[tokio::test]
async fn a_drop_made_before_the_read_keeps_its_relation_on_the_stored_order() {
    let (_root, mut harness, db) = storing().await;
    let mut stored = Arrangement::default();
    stored.apply(Change::Before(SectionId::Devices, SectionId::Favorites));
    assert_eq!(
        stored.order()[..2],
        [SectionId::Devices, SectionId::Favorites]
    );
    let turn = press(&mut harness, SectionId::Devices).await;
    for message in [
        FavoritesMessage::HeadHeld(SectionId::Devices, turn),
        FavoritesMessage::HeadOver(SectionId::Favorites),
        FavoritesMessage::HeadReleased,
    ] {
        harness.send(send(message)).await;
    }
    assert_eq!(
        order(&harness)[..2],
        [SectionId::Devices, SectionId::Favorites]
    );
    harness
        .app
        .apply(send(FavoritesMessage::Arranged(Some(stored))));
    assert_eq!(
        order(&harness)[..2],
        [SectionId::Devices, SectionId::Favorites]
    );
    store(
        db.clone(),
        harness.app.drive_bar.favorites.arrangement.clone(),
    )
    .await;
    let written = load(&db).await.expect("loaded");
    assert_eq!(
        written.order()[..2],
        [SectionId::Devices, SectionId::Favorites]
    );
}

#[tokio::test]
async fn a_drop_down_before_the_read_lands_right_after_its_target() {
    let (_root, mut harness, _db) = storing().await;
    let turn = press(&mut harness, SectionId::Favorites).await;
    for message in [
        FavoritesMessage::HeadHeld(SectionId::Favorites, turn),
        FavoritesMessage::HeadOver(SectionId::Devices),
        FavoritesMessage::HeadReleased,
    ] {
        harness.send(send(message)).await;
    }
    let mut stored = Arrangement::default();
    stored.apply(Change::End(SectionId::Devices));
    harness
        .app
        .apply(send(FavoritesMessage::Arranged(Some(stored))));
    assert_eq!(
        order(&harness),
        [
            SectionId::Connections,
            SectionId::Shares,
            SectionId::Devices,
            SectionId::Favorites
        ],
        "right after Devices"
    );
}

#[tokio::test]
async fn a_drop_down_keeps_its_place_after_the_target_when_a_section_between_is_hidden() {
    let (_root, mut harness, _db) = storing().await;
    let turn = press(&mut harness, SectionId::Favorites).await;
    for message in [
        FavoritesMessage::HeadHeld(SectionId::Favorites, turn),
        FavoritesMessage::HeadOver(SectionId::Devices),
        FavoritesMessage::HeadReleased,
    ] {
        harness.send(send(message)).await;
    }
    let mut stored = Arrangement::default();
    stored.apply(Change::End(SectionId::Favorites));
    stored.apply(Change::Before(SectionId::Shares, SectionId::Connections));
    assert_eq!(
        stored.order(),
        [
            SectionId::Devices,
            SectionId::Shares,
            SectionId::Connections,
            SectionId::Favorites
        ]
    );
    harness
        .app
        .apply(send(FavoritesMessage::Arranged(Some(stored))));
    assert_eq!(
        order(&harness),
        [
            SectionId::Devices,
            SectionId::Favorites,
            SectionId::Shares,
            SectionId::Connections
        ],
        "Favorites directly after Devices, the empty Connections not in between"
    );
}

#[tokio::test]
async fn the_stored_arrangement_is_exactly_what_the_window_wrote() {
    let (_root, mut harness, db) = storing().await;
    harness.app.apply(send(FavoritesMessage::Arranged(Some(
        Arrangement::default(),
    ))));
    harness
        .app
        .apply(fold(FavoritesSection::Connections, Some(true)));
    harness.app.apply(send(FavoritesMessage::Stored));
    harness.app.apply(move_to(
        FavoritesSection::Shares,
        Some(FavoritesSection::Favorites),
    ));
    harness.app.apply(send(FavoritesMessage::Stored));
    harness.app.write_now().expect("a write").await;
    let mut expected = Arrangement::default();
    expected.apply(Change::Fold(SectionId::Connections, Some(true)));
    expected.apply(Change::Before(SectionId::Shares, SectionId::Favorites));
    let loaded = load(&db).await.expect("loaded");
    assert_eq!(loaded, expected);
    assert_eq!(
        loaded.order(),
        [
            SectionId::Shares,
            SectionId::Favorites,
            SectionId::Devices,
            SectionId::Connections
        ]
    );
    assert!(!loaded.is_open(SectionId::Connections));
}

#[test]
fn a_hold_ends_when_the_window_loses_focus_as_when_the_pointer_leaves() {
    let cancel = |event| head_event(event, Status::Ignored, window::Id::unique());
    let is_cancel = |message: Option<Message>| {
        matches!(
            message,
            Some(Message::Drive(DriveMessage::Favorites(
                FavoritesMessage::HeadCancel
            )))
        )
    };
    assert!(is_cancel(cancel(Event::Window(window::Event::Unfocused))));
    assert!(is_cancel(cancel(Event::Mouse(
        iced::mouse::Event::CursorLeft
    ))));
    assert!(cancel(Event::Window(window::Event::Focused)).is_none());
}

fn sections_wanted(on: bool) -> Message {
    send(FavoritesMessage::Read(Wanted {
        places: false,
        sections: on,
    }))
}

#[tokio::test]
async fn the_sections_off_and_on_again_show_the_fold_and_order_that_were_on_screen() {
    let (_root, mut harness, db) = storing().await;
    show_column(&mut harness);
    let read = load(&db).await;
    harness.app.apply(send(FavoritesMessage::Arranged(read)));
    drop(harness.app.favorites_sync(true));
    harness
        .app
        .apply(fold(FavoritesSection::Shares, Some(true)));
    harness.app.apply(move_to(
        FavoritesSection::Devices,
        Some(FavoritesSection::Favorites),
    ));
    store(
        db.clone(),
        harness.app.drive_bar.favorites.arrangement.clone(),
    )
    .await;
    harness.app.apply(send(FavoritesMessage::Stored));
    let stored = load(&db).await;
    let shown = order(&harness);
    harness.app.apply(sections_wanted(false));
    assert!(!harness.app.drive_bar.favorites.sections(), "no sections");
    for message in [
        fold(FavoritesSection::Connections, Some(true)),
        move_to(FavoritesSection::Shares, None),
    ] {
        assert!(harness.app.apply(message).is_empty(), "nothing is written");
    }
    assert!(
        harness.app.arrangement_wanted().is_none(),
        "nothing is read"
    );
    assert_eq!(
        load(&db).await,
        stored,
        "the stored arrangement is as it was"
    );
    harness.app.apply(sections_wanted(true));
    assert!(harness.app.drive_bar.favorites.sections());
    assert!(!is_open(&harness, SectionId::Shares), "the fold stays");
    assert!(is_open(&harness, SectionId::Connections), "nothing else");
    assert_eq!(order(&harness), shown, "the order stays");
    assert_eq!(harness.app.drive_bar.favorites.memory, Memory::Read);
    assert!(harness.app.arrangement_wanted().is_none(), "no second read");
}
