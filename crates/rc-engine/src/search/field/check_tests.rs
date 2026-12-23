//! The condition of a running search, with a fake plugin (`columns/content/fake.rs`).

use std::{sync::Arc, time::Duration};

use rc_vfs::{BackendId, EntryKind, LocalFs};

use super::*;
use crate::{
    EngineEvent,
    columns::content_fake as fake,
    search::{FieldCompare, SearchEvent, SearchQuery, Walk},
    test_support,
};

fn query() -> FieldQuery {
    FieldQuery {
        field: "fake.size.px".to_owned(),
        compare: FieldCompare::Greater,
        value: "5".to_owned(),
    }
}

/// The plugins changed under the search: the condition is resolved again, and a field that is
/// gone leaves the file unread instead of passing it or failing it in silence.
#[tokio::test]
async fn a_condition_is_resolved_again_once_the_plugins_changed() {
    let (root, engine) = test_support::engine(&[("a.val", "7")]).await;
    let seen = fake::attach(&engine, Duration::ZERO);
    let folder = VfsPath::local(root.path());
    let entry = Entry {
        size: 1,
        ..Entry::new("a.val", EntryKind::File)
    };
    let mut check = FieldCheck::new(&engine, &query(), &SearchCancel::default())
        .await
        .expect("on offer");
    assert_eq!(check.judge(&folder, &entry).await, Verdict::Passes);
    check.active = None;
    assert_eq!(check.judge(&folder, &entry).await, Verdict::Passes);

    seen.off.store(true, Ordering::Relaxed);
    engine.content_notes(&EngineEvent::PluginsChanged);
    check.active = None;
    assert_eq!(
        check.judge(&folder, &entry).await,
        Verdict::Unread("search_field_unknown")
    );
}

/// A walk whose condition nothing answers finds nothing, not everything.
#[tokio::test]
async fn a_walk_without_the_plugins_finds_nothing() {
    let root = test_support::tree(&[("a.val", "7"), ("b.txt", "x")]);
    let query = SearchQuery {
        field: Some(query()),
        ..SearchQuery::default()
    };
    let mut walk = Walk::new(
        Arc::new(LocalFs::new()),
        BackendId::Local,
        vec![root.path().to_path_buf()],
        query.compile().expect("valid"),
        SearchCancel::default(),
    );
    while let Some(event) = walk.next().await {
        assert!(!matches!(event, SearchEvent::Hit(_)), "{event:?}");
    }
    assert_eq!(walk.stats().hits, 0);
}
