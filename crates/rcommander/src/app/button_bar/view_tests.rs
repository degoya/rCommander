use rc_engine::BarPlace;

use super::{bar_id, item_id, more_id};

#[test]
fn every_item_has_an_id_of_its_own() {
    let ids = [
        bar_id(BarPlace::Horizontal),
        bar_id(BarPlace::Vertical),
        item_id(BarPlace::Horizontal, 0),
        item_id(BarPlace::Horizontal, 1),
        item_id(BarPlace::Vertical, 0),
        more_id(BarPlace::Horizontal),
        more_id(BarPlace::Vertical),
    ];
    for (at, id) in ids.iter().enumerate() {
        for other in &ids[at + 1..] {
            assert_ne!(id, other);
        }
    }
}
