use rc_db::Db;
use rc_engine::FavoritesSection;

use super::{Arrangement, Change, KEY, SectionId, Stored, load, save};

fn fold(arrangement: &mut Arrangement, id: SectionId, folded: Option<bool>) -> bool {
    arrangement.apply(Change::Fold(id, folded))
}

#[test]
fn turning_a_section_over_twice_opens_it_again() {
    let mut arrangement = Arrangement::default();
    assert!(fold(&mut arrangement, SectionId::Devices, None));
    assert!(!arrangement.is_open(SectionId::Devices));
    assert!(arrangement.is_open(SectionId::Connections));
    assert!(fold(&mut arrangement, SectionId::Devices, None));
    assert_eq!(arrangement, Arrangement::default());
}

#[test]
fn a_section_dropped_on_another_takes_its_place_up_or_down() {
    let mut arrangement = Arrangement::default();
    assert!(arrangement.apply(Change::Drop(SectionId::Favorites, SectionId::Connections)));
    assert_eq!(
        arrangement.order(),
        [
            SectionId::Devices,
            SectionId::Connections,
            SectionId::Favorites,
            SectionId::Shares
        ]
    );
    assert!(arrangement.apply(Change::Drop(SectionId::Shares, SectionId::Devices)));
    assert_eq!(arrangement.order()[0], SectionId::Shares);
    assert!(!arrangement.apply(Change::Drop(SectionId::Shares, SectionId::Shares)));
}

#[test]
fn a_section_is_folded_unfolded_or_turned_over_and_says_whether_it_changed() {
    let mut arrangement = Arrangement::default();
    assert!(
        !fold(&mut arrangement, SectionId::Shares, Some(false)),
        "open already"
    );
    assert!(fold(&mut arrangement, SectionId::Shares, Some(true)));
    assert!(
        !fold(&mut arrangement, SectionId::Shares, Some(true)),
        "folded already"
    );
    assert!(!arrangement.is_open(SectionId::Shares));
    assert!(
        fold(&mut arrangement, SectionId::Shares, None),
        "turned over: open"
    );
    assert!(arrangement.is_open(SectionId::Shares));
    assert!(
        fold(&mut arrangement, SectionId::Shares, None),
        "turned over: folded"
    );
    assert!(!arrangement.is_open(SectionId::Shares));
    assert!(arrangement.is_open(SectionId::Devices), "only that one");
}

#[test]
fn a_section_put_before_another_stands_just_before_it() {
    let mut arrangement = Arrangement::default();
    assert!(arrangement.apply(Change::Before(SectionId::Shares, SectionId::Devices)));
    assert_eq!(
        arrangement.order(),
        [
            SectionId::Favorites,
            SectionId::Shares,
            SectionId::Devices,
            SectionId::Connections
        ]
    );
    assert!(
        arrangement.apply(Change::Before(SectionId::Favorites, SectionId::Connections)),
        "down past two others, just before the last"
    );
    assert_eq!(
        arrangement.order(),
        [
            SectionId::Shares,
            SectionId::Devices,
            SectionId::Favorites,
            SectionId::Connections
        ]
    );
    assert!(
        !arrangement.apply(Change::Before(SectionId::Devices, SectionId::Favorites)),
        "already just before it"
    );
    assert!(!arrangement.apply(Change::Before(SectionId::Devices, SectionId::Devices)));
}

#[test]
fn a_section_moves_to_the_end_unless_it_is_there() {
    let mut arrangement = Arrangement::default();
    assert!(!arrangement.apply(Change::End(SectionId::Shares)));
    assert!(arrangement.apply(Change::End(SectionId::Favorites)));
    assert_eq!(
        arrangement.order(),
        [
            SectionId::Devices,
            SectionId::Connections,
            SectionId::Shares,
            SectionId::Favorites
        ]
    );
}

#[test]
fn the_engine_names_its_sections_as_the_window_does() {
    for (section, id) in [
        (FavoritesSection::Favorites, SectionId::Favorites),
        (FavoritesSection::Devices, SectionId::Devices),
        (FavoritesSection::Connections, SectionId::Connections),
        (FavoritesSection::Shares, SectionId::Shares),
    ] {
        assert_eq!(SectionId::from(section), id);
        let named = serde_json::to_value(section).expect("json");
        assert_eq!(named, id.key(), "the stored name is the command's");
    }
}

#[test]
fn the_standard_arrangement_stores_nothing_to_remember() {
    let stored = Arrangement::default().stored();
    assert!(stored.folded.is_empty() && stored.order.is_empty());
}

#[test]
fn what_is_stored_reads_back_the_same() {
    let mut arrangement = Arrangement::default();
    fold(&mut arrangement, SectionId::Shares, None);
    fold(&mut arrangement, SectionId::Devices, None);
    assert!(arrangement.apply(Change::Drop(SectionId::Shares, SectionId::Favorites)));
    assert_eq!(Arrangement::parse(&arrangement.stored()), arrangement);
}

#[test]
fn stored_names_that_are_wrong_still_give_every_section_once() {
    let stored = Stored {
        folded: vec!["bogus".to_owned(), "shares".to_owned()],
        order: ["shares", "shares", "nonsense", "devices"]
            .map(str::to_owned)
            .to_vec(),
    };
    let arrangement = Arrangement::parse(&stored);
    assert_eq!(
        arrangement.order(),
        [
            SectionId::Shares,
            SectionId::Devices,
            SectionId::Favorites,
            SectionId::Connections
        ]
    );
    assert!(!arrangement.is_open(SectionId::Shares));
    assert!(arrangement.is_open(SectionId::Devices));
}

#[tokio::test]
async fn nothing_stored_is_the_standard_arrangement() {
    let db = Db::open_in_memory().await.expect("db");
    assert_eq!(load(&db).await, Some(Arrangement::default()));
}

#[tokio::test]
async fn an_unparsable_value_loads_as_the_standard_arrangement() {
    let db = Db::open_in_memory().await.expect("db");
    db.set(KEY, &"not an arrangement").await.expect("set");
    assert_eq!(load(&db).await, Some(Arrangement::default()));
}

#[tokio::test]
async fn a_value_without_an_order_or_without_folds_still_loads() {
    let db = Db::open_in_memory().await.expect("db");
    db.set(KEY, &serde_json::json!({ "folded": ["shares"] }))
        .await
        .expect("set");
    let loaded = load(&db).await.expect("loaded");
    assert!(!loaded.is_open(SectionId::Shares));
    assert_eq!(loaded.order(), SectionId::ALL);
    db.set(KEY, &serde_json::json!({ "order": ["shares"] }))
        .await
        .expect("set");
    let loaded = load(&db).await.expect("loaded");
    assert_eq!(loaded.order()[0], SectionId::Shares);
    assert!(loaded.is_open(SectionId::Shares));
}

#[tokio::test]
async fn a_database_that_cannot_be_read_loads_as_none() {
    let db = Db::open_in_memory().await.expect("db");
    db.clone().close().await;
    assert_eq!(load(&db).await, None, "not taken for an empty one");
}

#[test]
fn a_drop_is_located_by_the_section_it_lands_next_to() {
    let arrangement = Arrangement::default();
    let located = |id, target| arrangement.located(Change::Drop(id, target));
    assert_eq!(
        located(SectionId::Devices, SectionId::Favorites),
        Change::Before(SectionId::Devices, SectionId::Favorites)
    );
    assert_eq!(
        located(SectionId::Favorites, SectionId::Connections),
        Change::After(SectionId::Favorites, SectionId::Connections)
    );
    assert_eq!(
        located(SectionId::Favorites, SectionId::Shares),
        Change::After(SectionId::Favorites, SectionId::Shares)
    );
    assert_eq!(
        located(SectionId::Shares, SectionId::Shares),
        Change::Drop(SectionId::Shares, SectionId::Shares)
    );
}

#[test]
fn a_section_put_after_another_stands_just_after_it() {
    let mut arrangement = Arrangement::default();
    assert!(arrangement.apply(Change::After(SectionId::Favorites, SectionId::Connections)));
    assert_eq!(
        arrangement.order(),
        [
            SectionId::Devices,
            SectionId::Connections,
            SectionId::Favorites,
            SectionId::Shares
        ]
    );
    assert!(!arrangement.apply(Change::After(SectionId::Favorites, SectionId::Connections)));
    let before = arrangement.order().to_vec();
    assert!(!arrangement.apply(Change::After(SectionId::Shares, SectionId::Shares)));
    assert_eq!(arrangement.order(), before);
}

#[tokio::test]
async fn a_saved_arrangement_is_loaded_again() {
    let db = Db::open_in_memory().await.expect("db");
    let mut arrangement = Arrangement::default();
    fold(&mut arrangement, SectionId::Connections, None);
    assert!(arrangement.apply(Change::Drop(SectionId::Devices, SectionId::Shares)));
    save(&db, &arrangement).await.expect("saved");
    assert_eq!(load(&db).await, Some(arrangement));
}
