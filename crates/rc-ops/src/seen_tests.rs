use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use rc_vfs::VfsPath;

use super::Relisted;

/// A listing is read again after a short while; one that took long is believed longer.
#[test]
fn a_listing_is_believed_for_a_short_while() {
    let at = Instant::now();
    let listed = |took| Relisted {
        folder: VfsPath::local("/r"),
        entries: HashMap::new(),
        at,
        took: Duration::from_secs(took),
    };
    let after = |secs| at + Duration::from_secs(secs);
    assert!(listed(0).fresh(after(4)));
    assert!(!listed(0).fresh(after(5)));
    assert!(listed(3).fresh(after(29)));
    assert!(!listed(3).fresh(after(30)));
}
