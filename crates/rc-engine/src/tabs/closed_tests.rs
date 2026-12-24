use std::{sync::atomic::Ordering, time::Duration};

use tempfile::TempDir;

use super::*;
use crate::{
    AuthMethod, Command, ConnectionDraft, ConnectionKind, CursorTarget, FileFilter, LockTabRequest,
    OpenTabRequest, PanelRequest, PanelState, SortKey, SortOrder, SwapRequest, TabRequest,
    plugins::tree_testing::{FULL, FakeTree, at},
    test_support::{self, expect_tabs},
};

const LEFT: PanelId = PanelId::Left;
const RIGHT: PanelId = PanelId::Right;

async fn engine() -> (TempDir, Engine) {
    test_support::engine(&[
        ("a/inner/one.txt", "1"),
        ("a/inner/two.md", "22"),
        ("b/", ""),
        ("c/", ""),
        ("d/", ""),
    ])
    .await
}

async fn run(engine: &Engine, command: Command) -> Outcome {
    engine.dispatch(command).await.expect("command")
}

fn reopen(panel: PanelId) -> Command {
    Command::ReopenTab(PanelRequest { panel: Some(panel) })
}

fn close(tab: Option<TabId>) -> Command {
    Command::CloseTab(TabRequest {
        panel: Some(LEFT),
        tab,
    })
}

async fn open(engine: &Engine, path: &str) {
    let request = OpenTabRequest {
        panel: Some(LEFT),
        path: Some(path.into()),
        ..OpenTabRequest::default()
    };
    run(engine, Command::OpenTab(request)).await;
}

/// The left panel with the tabs `<root>`, a, b, c and d, the last one shown.
async fn five_tabs(root: &TempDir, engine: &Engine) {
    for name in ["a", "b", "c", "d"] {
        let path = root.path().join(name);
        open(engine, &path.to_string_lossy()).await;
    }
}

/// The last part of each tab's folder; the root's is `.`.
fn row(root: &TempDir, engine: &Engine, panel: PanelId) -> Vec<String> {
    engine
        .tabs(panel)
        .iter()
        .map(|tab| {
            if tab.path.path == root.path() {
                return ".".to_owned();
            }
            let name = tab.path.path.file_name().unwrap_or_default();
            name.to_string_lossy().into_owned()
        })
        .collect()
}

/// The shown tab of `panel` with everything it keeps, under the id 0.
fn shown(engine: &Engine, panel: PanelId) -> Tab {
    let mut state = engine.state();
    state.sync_tab(panel);
    Tab {
        id: TabId(0),
        ..state.tabs.set(panel).active_tab().clone()
    }
}

/// A closed tab of the left panel at `path`, as if it had been open.
fn closed_at(engine: &Engine, path: VfsPath) {
    let mut state = engine.state();
    let tab = state
        .tabs
        .new_tab(path, SortOrder::default(), ListMode::Full);
    state.tabs.push(LEFT, tab);
    let last = state.tabs.set(LEFT).tabs().len() - 1;
    assert!(state.tabs.close(LEFT, last));
}

/// The acceptance check of RC-130-74: folder, history, order, view, name, lock, filter, cursor and
/// place, for a tab closed while it was shown and for one closed in the background.
#[tokio::test]
async fn a_reopened_tab_is_as_it_was() {
    let (root, engine) = engine().await;
    open(&engine, &root.path().join("a").to_string_lossy()).await;
    let panel = Some(LEFT);
    let commands = [
        Command::Navigate {
            panel,
            path: "inner".into(),
        },
        Command::Sort {
            panel,
            key: SortKey::Size,
            descending: Some(true),
        },
        Command::SetListMode {
            panel,
            mode: ListMode::Brief,
        },
        Command::RenameTab {
            panel,
            tab: None,
            title: Some("Work".into()),
        },
        Command::SetFileFilter {
            panel,
            filter: Some(FileFilter::Mask("*.txt".into())),
        },
        Command::SetCursor {
            panel,
            target: CursorTarget::Name("one.txt".into()),
        },
        Command::LockTab(LockTabRequest {
            panel,
            tab: None,
            locked: Some(true),
        }),
    ];
    for command in commands {
        run(&engine, command).await;
    }
    let kept = engine.tabs(LEFT)[1].id;
    open(&engine, &root.path().join("b").to_string_lossy()).await;
    let select = |tab| Command::SelectTab(crate::SelectTabRequest { panel, tab });
    run(&engine, select(kept)).await;
    let before = shown(&engine, LEFT);
    assert_eq!(before.history.entries().len(), 2);
    assert_eq!(before.cursor.as_deref(), Some("one.txt"));
    assert_eq!(before.title.as_deref(), Some("Work"));
    assert!(before.locked);
    assert_eq!(row(&root, &engine, LEFT), [".", "inner", "b"]);

    // The shown tab.
    run(&engine, close(None)).await;
    assert_eq!(row(&root, &engine, LEFT), [".", "b"]);
    let tabs = expect_tabs(run(&engine, reopen(LEFT)).await);
    assert!(tabs[1].active, "{tabs:?}");
    assert_ne!(tabs[1].id, kept, "an id is never used again");
    assert_eq!(row(&root, &engine, LEFT), [".", "inner", "b"]);
    assert_eq!(shown(&engine, LEFT), before);
    let names: Vec<String> = engine
        .panel(LEFT)
        .entries
        .iter()
        .map(|entry| entry.name.clone())
        .collect();
    assert_eq!(names, ["one.txt"], "the filter works");

    // In the background.
    run(&engine, select(tabs[0].id)).await;
    run(&engine, close(Some(tabs[1].id))).await;
    let tabs = expect_tabs(run(&engine, reopen(LEFT)).await);
    assert!(tabs[1].active, "{tabs:?}");
    assert_eq!(shown(&engine, LEFT), before);
}

#[tokio::test]
async fn the_tabs_come_back_in_reverse_order() {
    let (root, engine) = engine().await;
    five_tabs(&root, &engine).await;
    let tabs = engine.tabs(LEFT);
    // b, then the root's, then d.
    for tab in [&tabs[2], &tabs[0], &tabs[4]] {
        run(&engine, close(Some(tab.id))).await;
    }
    assert_eq!(row(&root, &engine, LEFT), ["a", "c"]);
    for expected in [
        vec!["a", "c", "d"],
        vec![".", "a", "c", "d"],
        vec![".", "a", "b", "c", "d"],
    ] {
        run(&engine, reopen(LEFT)).await;
        assert_eq!(row(&root, &engine, LEFT), expected);
    }
    assert!(!engine.can_reopen_tab(LEFT));
}

#[tokio::test]
async fn only_the_last_twenty_are_remembered() {
    let (root, engine) = engine().await;
    for number in 0..=REOPEN_LIMIT {
        closed_at(&engine, VfsPath::local(root.path().join("a")));
        let mut state = engine.state();
        let closed = &mut state.tabs.closed.rows[LEFT.index()];
        closed.last_mut().expect("closed").tab.title = Some(number.to_string());
    }
    for number in (1..=REOPEN_LIMIT).rev() {
        run(&engine, reopen(LEFT)).await;
        let title = shown(&engine, LEFT).title;
        assert_eq!(title, Some(number.to_string()));
    }
    let error = engine.dispatch(reopen(LEFT)).await.expect_err("dropped");
    assert_eq!(error.code(), "no_closed_tab");
}

#[tokio::test]
async fn closing_all_tabs_is_taken_back_tab_by_tab() {
    let (root, engine) = engine().await;
    five_tabs(&root, &engine).await;
    let middle = engine.tabs(LEFT)[2].id;
    let select = Command::SelectTab(crate::SelectTabRequest {
        panel: Some(LEFT),
        tab: middle,
    });
    run(&engine, select).await;
    let close_all = Command::CloseAllTabs {
        panel: Some(LEFT),
        include_locked: false,
    };
    run(&engine, close_all).await;
    assert_eq!(row(&root, &engine, LEFT), ["b"]);
    for _ in 0..4 {
        assert!(engine.can_reopen_tab(LEFT));
        run(&engine, reopen(LEFT)).await;
    }
    assert_eq!(row(&root, &engine, LEFT), [".", "a", "b", "c", "d"]);
    assert!(!engine.can_reopen_tab(LEFT));
}

#[tokio::test]
async fn nothing_closed_is_a_clear_refusal() {
    let (root, engine) = engine().await;
    assert!(!engine.can_reopen_tab(LEFT));
    let error = engine.dispatch(reopen(LEFT)).await.expect_err("nothing");
    assert_eq!(error.code(), "no_closed_tab");
    // Each panel remembers its own.
    closed_at(&engine, VfsPath::local(root.path().join("a")));
    assert!(engine.can_reopen_tab(LEFT) && !engine.can_reopen_tab(RIGHT));
    let error = engine.dispatch(reopen(RIGHT)).await.expect_err("nothing");
    assert_eq!(error.code(), "no_closed_tab");
}

#[tokio::test]
async fn a_folder_that_is_gone_gives_way_to_the_nearest_above() {
    let (root, engine) = engine().await;
    let gone = root.path().join("a").join("inner");
    closed_at(&engine, VfsPath::local(&gone));
    std::fs::remove_dir_all(&gone).expect("removed");
    run(&engine, reopen(LEFT)).await;
    assert_eq!(row(&root, &engine, LEFT), [".", "a"]);
    assert_eq!(
        engine.panel(LEFT).path,
        VfsPath::local(root.path().join("a"))
    );
}

/// A tab whose server cannot be reached stays the next to open; once its connection is deleted it
/// is passed.
#[tokio::test]
async fn a_tab_that_does_not_open_stays_remembered() {
    let (root, engine) = test_support::engine_with_db(&[("a/", "")]).await;
    let draft = ConnectionDraft {
        kind: ConnectionKind::Ftp,
        username: Some("web".into()),
        auth_method: AuthMethod::Password,
        ..ConnectionDraft::new("web", "127.0.0.1")
    };
    let create = Command::CreateConnection {
        folder_id: None,
        connection: draft,
    };
    let Outcome::Connection { connection } = run(&engine, create).await else {
        panic!("a connection");
    };
    let server = VfsPath {
        backend: BackendId::Ftp {
            connection_id: connection.id.0,
        },
        path: "/srv".into(),
    };
    closed_at(&engine, VfsPath::local(root.path().join("a")));
    closed_at(&engine, server);
    let remembered = engine.state().tabs.closed.clone();
    let before = engine.tabs(LEFT);
    for _ in 0..2 {
        // No password is stored and there is no vault.
        engine.dispatch(reopen(LEFT)).await.expect_err("no login");
        assert_eq!(engine.state().tabs.closed, remembered);
        assert_eq!(engine.tabs(LEFT), before, "the panel stays as it was");
    }
    run(&engine, Command::DeleteConnection { id: connection.id }).await;
    run(&engine, reopen(LEFT)).await;
    assert_eq!(row(&root, &engine, LEFT), [".", "a"]);
    assert!(!engine.can_reopen_tab(LEFT));
}

#[tokio::test]
async fn swapped_tab_rows_take_their_closed_tabs_along() {
    let (root, engine) = engine().await;
    closed_at(&engine, VfsPath::local(root.path().join("a")));
    let swap = |with_tabs| Command::SwapPanels(SwapRequest { with_tabs });
    run(&engine, swap(false)).await;
    assert!(engine.can_reopen_tab(LEFT), "the folders alone");
    run(&engine, swap(true)).await;
    assert!(!engine.can_reopen_tab(LEFT));
    run(&engine, reopen(RIGHT)).await;
    assert_eq!(row(&root, &engine, RIGHT), [".", "a"]);
    assert_eq!(row(&root, &engine, LEFT), ["."]);
}

#[tokio::test]
async fn two_calls_at_once_open_two_tabs() {
    let (root, engine) = engine().await;
    five_tabs(&root, &engine).await;
    let tabs = engine.tabs(LEFT);
    run(&engine, close(Some(tabs[1].id))).await;
    run(&engine, close(Some(tabs[2].id))).await;
    let (first, second, third) = tokio::join!(
        engine.dispatch(reopen(LEFT)),
        engine.dispatch(reopen(LEFT)),
        engine.dispatch(reopen(LEFT)),
    );
    let refused: Vec<&str> = [&first, &second, &third]
        .into_iter()
        .filter_map(|answer| answer.as_ref().err().map(EngineError::code))
        .collect();
    assert_eq!(refused, ["no_closed_tab"]);
    let mut names = row(&root, &engine, LEFT);
    names.sort();
    assert_eq!(names, [".", "a", "b", "c", "d"], "none twice, none lost");
}

/// Nobody waits for a tab any more: it returns to the memory, to the side its row is on by then.
#[tokio::test]
async fn a_call_given_up_loses_no_tab() {
    let (_root, engine) = engine().await;
    let fake = FakeTree::planted(&engine, FULL);
    fake.dir("/docs");
    fake.silent.store(true, Ordering::SeqCst);
    closed_at(&engine, at("/docs"));
    let remembered = engine.state().tabs.closed.rows[LEFT.index()].clone();
    let mut opening = Box::pin(engine.dispatch(reopen(LEFT)));
    let waited = tokio::time::timeout(Duration::from_millis(50), &mut opening).await;
    assert!(waited.is_err(), "the plugin does not answer");
    assert!(!engine.can_reopen_tab(LEFT), "it is being opened");
    engine.state().tabs.swap();
    drop(opening);
    assert!(!engine.can_reopen_tab(LEFT));
    assert_eq!(engine.state().tabs.closed.rows[RIGHT.index()], remembered);
}

/// `tab_open` refuses an agent a share (RC-080-10), and so does a closed tab on one; the answer does
/// not name it, and the person can open it still.
#[tokio::test]
async fn an_agent_opens_no_closed_tab_on_a_share() {
    let (root, engine) = engine().await;
    let share = r"\\server.example\private";
    let zip = VfsPath::archive(
        VfsPath::local(format!(r"{share}\a.zip")),
        rc_vfs::ArchiveFormat::Zip,
        "/",
    );
    for path in [VfsPath::local(share), zip] {
        closed_at(&engine, path);
        let remembered = engine.state().tabs.closed.clone();
        let error = engine
            .dispatch_mcp(reopen(LEFT))
            .await
            .expect_err("a share");
        assert_eq!(error.code(), "closed_tab_on_network");
        assert!(!error.to_string().contains("server.example"));
        assert_eq!(engine.state().tabs.closed, remembered);
    }
    closed_at(&engine, VfsPath::local(root.path().join("a")));
    let opened = engine.dispatch_mcp(reopen(LEFT)).await.expect("a folder");
    assert_eq!(expect_tabs(opened).len(), 2);
}

/// Pure state: a terminal tab comes back on its files, and what is taken from every tab of a panel
/// is taken from the closed ones too.
#[test]
fn a_closed_tab_keeps_no_terminal_column_set_or_panel_filter() {
    let state = PanelState::showing(VfsPath::local("/x"), Vec::new());
    let mut tabs = Tabs::new(&state, &state);
    let gone = ListMode::Custom { set: 7 };
    for view in [PanelView::Terminal, PanelView::Tree] {
        let mut tab = tabs.new_tab(VfsPath::local("/y"), SortOrder::default(), gone);
        tab.view = view;
        tabs.push(LEFT, tab);
        assert!(tabs.close(LEFT, 1));
    }
    assert!(!tabs.close(LEFT, 0), "the last tab stays");
    tabs.forget_mode(LEFT, gone);
    tabs.filter_all(LEFT, &FileFilter::Programs);
    let row = &tabs.closed.rows[LEFT.index()];
    let views: Vec<PanelView> = row.iter().map(|closed| closed.tab.view).collect();
    assert_eq!(views, [PanelView::Files, PanelView::Tree]);
    for closed in row {
        assert_eq!(closed.tab.mode, ListMode::Full);
        assert_eq!(closed.tab.file_filter, FileFilter::Programs);
        assert_eq!(closed.tab.shown, None);
    }
}
