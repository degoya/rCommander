use rc_engine::{JobState, QueueList};

use super::{QueueMenu, open};
use crate::app::queue_window::{
    QueueWindow,
    selection::tests::{at_once, entry},
};

fn lists() -> Vec<QueueList> {
    [(0, ""), (1, "NAS")]
        .map(|(id, name)| QueueList {
            id,
            name: name.into(),
            started: true,
            jobs: 0,
        })
        .to_vec()
}

fn labels(menu: &QueueMenu) -> Vec<&str> {
    menu.iter().map(|item| item.label.as_str()).collect()
}

#[test]
fn the_menu_offers_every_action_and_dims_what_does_not_apply() {
    let window = QueueWindow {
        entries: vec![entry(1, JobState::Running, None)],
        selected: Some(1),
        lists: lists(),
        ..QueueWindow::default()
    };
    let menu = open(&window);
    assert_eq!(
        labels(&menu),
        [
            "Move up",
            "Move down",
            "Move to the front",
            "Move to the end",
            "Move to NAS",
            "Move to a new list...",
            "Remove",
            "Select all",
            "Clear this list",
            "Clear all lists",
        ]
    );
    let enabled: Vec<bool> = menu.iter().map(|item| item.enabled).collect();
    assert_eq!(
        enabled,
        [
            false, false, false, false, true, true, true, true, true, true
        ],
        "a running job does not move within its lane"
    );
}

#[test]
fn an_empty_list_offers_only_to_clear_every_list() {
    let empty = open(&QueueWindow::default());
    let enabled: Vec<&str> = empty
        .iter()
        .filter(|item| item.enabled)
        .map(|item| item.label.as_str())
        .collect();
    assert_eq!(enabled, ["Clear all lists"], "an empty list");
}

/// A job run at once (RC-010-25) is paused and removed from the menu, but goes into no list.
#[test]
fn a_job_run_at_once_is_not_moved_into_a_list() {
    let window = QueueWindow {
        entries: vec![
            at_once(1, JobState::Running),
            entry(2, JobState::Queued, Some(0)),
        ],
        selected: Some(1),
        lists: lists(),
        ..QueueWindow::default()
    };
    let menu = open(&window);
    let enabled = |label: &str| {
        menu.iter()
            .find(|item| item.label == label)
            .map(|item| item.enabled)
    };
    assert_eq!(enabled("Move to NAS"), Some(false));
    assert_eq!(enabled("Move to a new list..."), Some(false));
    assert_eq!(enabled("Move up"), Some(false));
    assert_eq!(enabled("Remove"), Some(true));
}
