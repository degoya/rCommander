use std::sync::Arc;

use rc_vfs::{Entry, EntryKind};

use super::*;
use crate::SortKey;

fn file(name: String, size: u64) -> Entry {
    Entry {
        size,
        ..Entry::new(name, EntryKind::File)
    }
}

/// `count` files whose sizes run against their names.
fn listing(count: usize) -> Vec<Entry> {
    (0..count)
        .map(|index| {
            file(
                format!("file{index}"),
                u64::try_from(count - index).expect("fits"),
            )
        })
        .collect()
}

fn names(entries: &[Entry]) -> Vec<&str> {
    entries.iter().map(|entry| entry.name.as_str()).collect()
}

const BY_SIZE: SortOrder = SortOrder {
    key: SortKey::Size,
    descending: false,
};

fn inline(mut entries: Vec<Entry>) -> Vec<Entry> {
    sort_entries(&mut entries, BY_SIZE, Names::WINDOWS);
    entries
}

#[tokio::test]
async fn a_short_and_a_long_list_come_back_in_the_order_sort_entries_gives() {
    for count in [3, OFF_THREAD + 1] {
        let expected = inline(listing(count));
        let got = sorted(listing(count), BY_SIZE, Names::WINDOWS)
            .await
            .expect("sorted");
        assert_eq!(names(&got), names(&expected), "{count} entries");
    }
}

#[tokio::test]
async fn a_copy_leaves_the_listing_as_it_was() {
    for count in [3, OFF_THREAD + 1] {
        let listed: Arc<[Entry]> = listing(count).into();
        let got = sorted_copy(Arc::clone(&listed), BY_SIZE, Names::WINDOWS)
            .await
            .expect("sorted");
        assert_eq!(
            names(&got),
            names(&inline(listing(count))),
            "{count} entries"
        );
        assert_eq!(names(&listed), names(&listing(count)), "{count} entries");
    }
}
