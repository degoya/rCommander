use super::*;

fn dir(name: &str) -> VfsPath {
    VfsPath::local(format!("/{name}"))
}

fn entry(id: i64, parent_id: Option<i64>, folder: bool) -> HotlistEntry {
    HotlistEntry {
        id,
        parent_id,
        name: format!("n{id}"),
        folder,
        path: (!folder).then(|| dir(&format!("p{id}"))),
        target: None,
    }
}

fn labels(popup: &Popup) -> Vec<&str> {
    popup.rows.iter().map(|row| row.label.as_str()).collect()
}

/// The rows that are marked as shown.
fn current(popup: &Popup) -> Vec<usize> {
    let rows = popup.rows.iter().enumerate();
    rows.filter(|(_, row)| row.current)
        .map(|(at, _)| at)
        .collect()
}

#[test]
fn the_history_lists_newest_first_and_marks_the_folder_shown() {
    let popup = Popup::history(PanelId::Left, &[dir("a"), dir("b"), dir("c")], 1);
    assert_eq!(labels(&popup), ["/c", "/b", "/a"]);
    assert_eq!(current(&popup), [1]);
    assert_eq!(popup.rows[2].action, Some(PopupAction::HistoryJump(0)));
}

#[test]
fn hotlist_folders_are_headings() {
    let items = [entry(1, None, true), entry(2, Some(1), false)];
    let popup = Popup::hotlist(PanelId::Right, &items);
    assert_eq!(popup.rows.len(), 4, "the items, add and configure");
    assert_eq!(popup.rows[0].action, None, "a heading takes nothing");
    assert_eq!(popup.rows[1].depth, 1);
    assert_eq!(popup.rows[1].action, Some(PopupAction::OpenHotlist(2)));
    assert_eq!(popup.rows[3].action, Some(PopupAction::Configure));
    assert!(current(&popup).is_empty());
}

#[test]
fn an_empty_hotlist_still_offers_to_add_the_folder() {
    let popup = Popup::hotlist(PanelId::Left, &[]);
    assert_eq!(popup.rows.len(), 3);
    assert_eq!(popup.rows[0].action, None);
    assert_eq!(popup.rows[1].action, Some(PopupAction::AddCurrent));
}

#[test]
fn a_tab_menu_offers_lock_copy_close_and_reopen() {
    let popup = Popup::tab_menu(PanelId::Left, TabId(4), true, None, true, |_| None);
    let actions: Vec<Option<PopupAction>> =
        popup.rows.iter().map(|row| row.action.clone()).collect();
    assert_eq!(
        actions,
        [
            Some(PopupAction::LockTab(TabId(4))),
            Some(PopupAction::CopyTab(TabId(4))),
            Some(PopupAction::CloseTab(TabId(4))),
            Some(PopupAction::ReopenTab),
            Some(PopupAction::RenameTab(TabId(4))),
            Some(PopupAction::CloseAllTabs),
        ]
    );
    assert!(popup.rows.iter().all(|row| row.key.is_none()));
}

/// With nothing to open again the entry is grey (RC-130-74): it stays and does nothing.
#[test]
fn a_tab_menu_greys_the_reopening_of_no_tab() {
    let popup = Popup::tab_menu(PanelId::Left, TabId(4), true, None, false, |_| None);
    let reopen = popup
        .rows
        .iter()
        .find(|row| row.label == t!("tabs.menu_reopen"))
        .expect("the entry stays");
    assert_eq!(reopen.action, None);
}

/// A tab on an SSH server turns to the other user's files (RC-120-78); another has no such entry.
#[test]
fn a_tab_menu_turns_a_servers_files_to_root_and_back() {
    for (root, label, turn) in [
        (false, t!("tabs.menu_root"), true),
        (true, t!("tabs.menu_login"), false),
    ] {
        let popup = Popup::tab_menu(PanelId::Left, TabId(4), false, Some(root), true, |_| None);
        let last = popup.rows.last().expect("a row");
        assert_eq!(last.label, label);
        assert_eq!(last.action, Some(PopupAction::RootFiles(TabId(4), turn)));
    }
}

/// Each entry asks for the key of the command it runs; one without a key shows none (RC-010-24).
#[test]
fn a_tab_menus_entries_show_their_commands_keys() {
    let popup = Popup::tab_menu(PanelId::Left, TabId(4), false, None, true, |command| {
        (command == "tabs.close").then(|| "Ctrl+W".to_owned())
    });
    let keys: Vec<Option<&str>> = popup.rows.iter().map(|row| row.key.as_deref()).collect();
    assert_eq!(keys, [None, None, Some("Ctrl+W"), None, None, None]);
}

fn tab(id: u64, title: &str, locked: bool, active: bool) -> TabView {
    TabView {
        id: TabId(id),
        title: title.to_owned(),
        path: dir(title),
        locked,
        renamed: false,
        active,
        unconnected: false,
    }
}

#[test]
fn the_list_of_tabs_names_each_with_its_path_and_marks_the_locked_one() {
    let tabs = [
        tab(1, "src", false, false),
        tab(2, "docs", true, true),
        tab(3, "tmp", false, false),
    ];
    let popup = Popup::tabs(PanelId::Right, &tabs);
    assert_eq!(popup.panel, PanelId::Right);
    assert_eq!(current(&popup), [1]);
    assert_eq!(labels(&popup), ["src", "*docs", "tmp"]);
    assert_eq!(popup.rows[2].detail, dir("tmp").path.display().to_string());
    assert_eq!(popup.rows[2].action, Some(PopupAction::SelectTab(TabId(3))));
}

/// RC-080-16: the list of a panel's terminal sessions marks the one shown.
#[test]
fn the_list_of_sessions_marks_the_one_shown() {
    let sessions = [
        (TermId(7), "pwsh".to_owned(), false),
        (TermId(9), "bash".to_owned(), true),
    ];
    let popup = Popup::sessions(PanelId::Right, sessions);
    assert_eq!(current(&popup), [1]);
    assert_eq!(
        popup.rows[0].action,
        Some(PopupAction::ShowTerminal(TermId(7)))
    );
}

/// RC-010-24: a tab goes to another row of the list of tabs; past an end and in another popup
/// nothing moves.
#[test]
fn a_tab_moves_in_the_list_of_tabs() {
    let tabs = [
        tab(1, "src", false, true),
        tab(2, "docs", false, false),
        tab(3, "tmp", false, false),
    ];
    let mut popup = Popup::tabs(PanelId::Left, &tabs);
    assert!(!popup.move_tab(TabId(1), 0), "there already");
    assert!(popup.move_tab(TabId(1), 1));
    assert_eq!(labels(&popup), ["docs", "src", "tmp"]);
    assert!(!popup.move_tab(TabId(3), 3), "past the end");
    assert!(!popup.move_tab(TabId(9), 0), "no such tab");
    let mut history = Popup::history(PanelId::Left, &[dir("a"), dir("b")], 1);
    assert!(!history.move_tab(TabId(1), 1));
}
