use std::sync::Arc;

use rc_vfs::{Entry, EntryKind, VfsPath};

use super::*;
use crate::{SortOrder, comments::Descriptions};

fn file(name: &str) -> Entry {
    Entry::new(name.to_owned(), EntryKind::File)
}

#[test]
fn comments_are_read_from_descript_ion_and_looked_up_without_regard_to_case() {
    let descriptions =
        Descriptions::parse("a.txt first\r\n\"b c.txt\" second\r\nA.TXT again\r\nnonsense\r\n");
    let comments = FolderComments::of(&descriptions);
    assert_eq!(
        comments.get("A.txt"),
        Some("first"),
        "the first line counts"
    );
    assert_eq!(comments.get("b c.txt"), Some("second"));
    assert_eq!(comments.get("missing"), None);
    assert_eq!(comments.len(), 3, "{comments:?}");
    assert!(!comments.is_empty());
}

#[test]
fn the_comments_stay_in_the_same_folder_only() {
    let columns = PanelColumns {
        manual: true,
        rule: Some(3),
        before_comments: Some(ListMode::Brief),
        comments: Some(Arc::new(FolderComments::default())),
        content: Some(Arc::default()),
        ..PanelColumns::default()
    };
    assert_eq!(columns.next(true), columns);
    let moved = columns.next(false);
    assert_eq!(moved.comments, None);
    assert_eq!(moved.content, None);
    assert!(moved.manual);
    assert_eq!(moved.rule, Some(3));
    assert_eq!(moved.before_comments, Some(ListMode::Brief));
}

#[test]
fn the_panel_sorts_by_its_comments_and_keeps_the_cursor_entry() {
    let path = VfsPath::local("/data");
    let mut panel = PanelState::showing(path, vec![file("a"), file("b"), file("c")]);
    panel.cursor = 2;
    panel.sort = SortOrder::default().choose(SortKey::Comment);
    panel.order_by_comments();
    let names = |panel: &PanelState| {
        panel
            .entries
            .iter()
            .map(|entry| entry.name.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(names(&panel), ["a", "b", "c"], "no comments read yet");

    let comments: FolderComments = [("a", "3"), ("b", "1"), ("c", "2")]
        .into_iter()
        .map(|(name, comment)| (name.to_owned(), comment.to_owned()))
        .collect();
    panel.columns.comments = Some(Arc::new(comments));
    panel.order_by_comments();
    assert_eq!(names(&panel), ["b", "c", "a"]);
    assert_eq!(panel.cursor, 1, "the cursor stays on c");
    assert_eq!(panel.comment("A"), Some("3"));
}

/// Where case tells two files apart, each has its own comment and none has the other's.
#[test]
fn names_that_differ_in_case_only_have_comments_of_their_own_where_case_counts() {
    let descriptions = Descriptions::parse("README big\r\nreadme small\r\nNOTES n\r\n");
    let comments = FolderComments::of(&descriptions.for_case(true));
    assert_eq!(comments.get("README"), Some("big"));
    assert_eq!(comments.get("readme"), Some("small"));
    assert_eq!(comments.get("notes"), None);
    assert_eq!(comments.len(), 3);
}
