use rc_engine::{FrequentFolder, PanelId, VfsPath};

use super::*;

fn dir(name: &str) -> VfsPath {
    VfsPath::local(format!("/{name}"))
}

fn opened() -> Popup {
    let history = Popup::history(PanelId::Left, &[dir("src"), dir("docs"), dir("tests")], 2);
    let frequent = [("projects", 9), ("downloads", 4)].map(|(name, visits)| FrequentFolder {
        path: dir(name),
        visits,
    });
    with_frequent(history, &frequent)
}

fn labels(popup: &Popup) -> Vec<&str> {
    popup.shown().iter().map(|row| row.label.as_str()).collect()
}

#[test]
fn the_most_visited_folders_follow_the_history() {
    let popup = opened();
    assert_eq!(
        popup.rows.len(),
        6,
        "three folders, a heading, two frequent ones"
    );
    assert!(popup.rows[3].action.is_none(), "the heading");
    assert_eq!(popup.rows[4].detail, "9");
    assert_eq!(popup.rows[5].action, Some(PopupAction::OpenFrequent(1)));
    assert_eq!(labels(&popup).len(), 6, "all while nothing is typed");
}

#[test]
fn what_is_typed_filters_the_history() {
    let mut popup = opened();
    popup.typed = "OC".into();
    assert_eq!(labels(&popup), ["/docs"], "part of the path, case ignored");
    popup.typed = "do".into();
    assert_eq!(
        labels(&popup),
        ["/docs", t!("history.frequent"), "/downloads"],
        "the heading stays above a matching folder"
    );
}

#[test]
fn wildcards_match_the_whole_path() {
    let mut popup = opened();
    popup.typed = "*s".into();
    assert_eq!(
        labels(&popup),
        [
            "/tests",
            "/docs",
            t!("history.frequent"),
            "/projects",
            "/downloads"
        ]
    );
}
