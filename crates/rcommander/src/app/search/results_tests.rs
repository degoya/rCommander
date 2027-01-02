use rc_engine::{Entry, EntryKind, VfsPath};

use super::*;

fn hit(n: usize) -> SearchHit {
    let name = format!("f{n}.txt");
    SearchHit {
        path: VfsPath::local(format!("/data/{name}")),
        entry: Entry {
            size: 1,
            ..Entry::new(name, EntryKind::File)
        },
    }
}

fn results(count: usize) -> Results {
    let mut results = Results::default();
    for n in 0..count {
        assert!(results.push(hit(n)));
    }
    results
}

#[test]
fn the_cursor_stays_inside_the_hits() {
    let mut list = results(100);
    list.step(12);
    assert_eq!((list.cursor(), list.chosen().cursor()), (12, Some(&12)));
    list.step(1000);
    assert_eq!(list.cursor(), 99);
    list.step(-1000);
    assert_eq!(list.cursor(), 0);
    list.point_at(29);
    assert_eq!(
        list.current().map(|hit| hit.entry.name.as_str()),
        Some("f29.txt")
    );
    list.point_at(100);
    assert_eq!(list.cursor(), 29, "no hit there");
}

#[test]
fn an_empty_list_has_no_hit_under_the_cursor() {
    let mut list = Results::default();
    list.step(1);
    assert_eq!(list.cursor(), 0);
    assert!(list.current().is_none());
}

/// A page is what the dialog's height holds, and a new search keeps it.
#[test]
fn a_new_search_starts_at_the_top_and_keeps_the_height() {
    let mut list = results(100);
    assert_eq!(list.page(), ROWS);
    list.set_page(5);
    list.step(40);
    list.clear();
    assert!(list.is_empty());
    assert_eq!((list.cursor(), list.page()), (0, 5));
    list.set_page(0);
    assert_eq!(list.page(), 1);
}

fn group(size: u64, names: &[usize]) -> rc_engine::search::DuplicateGroup {
    rc_engine::search::DuplicateGroup {
        size,
        files: names
            .iter()
            .map(|&n| {
                let hit = hit(n);
                rc_engine::search::DuplicateFile {
                    path: hit.path,
                    entry: hit.entry,
                    hard_link: false,
                }
            })
            .collect(),
    }
}

/// A duplicate result shows a line before each group; the cursor on it is on no hit, and the
/// hits remember their group for "Feed to listbox".
#[test]
fn groups_show_a_line_each_and_remember_their_files() {
    let mut list = Results::default();
    assert!(list.push_group(group(10, &[1, 2])));
    assert!(list.push_group(group(20, &[3, 4, 5])));
    assert!(list.is_duplicates());
    assert_eq!(
        (list.len(), list.row_count(), list.group_count()),
        (5, 7, 2)
    );
    assert_eq!(list.group_numbers(), [0, 0, 1, 1, 1]);
    assert_eq!(list.row(0), Some(Row::Group { size: 10, count: 2 }));
    assert_eq!(list.row(3), Some(Row::Group { size: 20, count: 3 }));
    assert_eq!(
        list.current(),
        None,
        "the cursor starts on the first group's line"
    );
    list.step(1);
    assert_eq!(
        list.current().map(|hit| hit.entry.name.as_str()),
        Some("f1.txt")
    );
    list.step(100);
    assert_eq!(list.cursor(), 6);
    list.clear();
    assert!(!list.is_duplicates());
    assert!(list.group_numbers().is_empty());
}
