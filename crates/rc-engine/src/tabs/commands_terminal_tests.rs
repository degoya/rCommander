//! RC-120-04: each folder tab shows its own files or terminal and owns its sessions. The tests
//! start `sh`, so they run on Unix, as the terminal tests do.

use std::time::Duration;

use tempfile::TempDir;

use super::*;
use crate::test_support::{self, expect_tabs, expect_terminal};
use crate::{
    Command, PanelView, TabId, TermId,
    tabs::requests::{OpenTabRequest, SelectTabRequest, TabRequest},
};

async fn engine() -> (TempDir, Engine) {
    test_support::engine(&[("alpha/", ""), ("beta/", "")]).await
}

async fn run(engine: &Engine, command: Command) -> Outcome {
    engine.dispatch(command).await.expect("command")
}

/// `sh` in the tab `panel` shows; the session's id.
async fn open_sh(engine: &Engine, panel: PanelId) -> TermId {
    let info = expect_terminal(
        run(
            engine,
            Command::OpenTerminal {
                panel: Some(panel),
                shell: Some("sh".into()),
                distro: None,
                cwd: None,
                size: None,
            },
        )
        .await,
    );
    assert!(info.shown, "a new terminal is shown at once");
    info.terminal
}

/// Ctrl+T on the left panel; the new tab's id.
async fn new_tab(engine: &Engine) -> TabId {
    let tabs = expect_tabs(run(engine, Command::OpenTab(OpenTabRequest::default())).await);
    tabs.iter().find(|tab| tab.active).expect("a shown tab").id
}

async fn select(engine: &Engine, panel: PanelId, tab: TabId) {
    run(
        engine,
        Command::SelectTab(SelectTabRequest {
            panel: Some(panel),
            tab,
        }),
    )
    .await;
}

fn active_tab(engine: &Engine, panel: PanelId) -> TabId {
    engine.state().active_tab(panel)
}

/// What `panel` shows: its view and the session of its terminal view.
fn looks(engine: &Engine, panel: PanelId) -> (PanelView, Option<TermId>) {
    (engine.panel(panel).view, engine.shown_terminal(panel))
}

fn sessions(engine: &Engine, panel: PanelId) -> Vec<TermId> {
    engine
        .panel_terminals(panel)
        .into_iter()
        .map(|info| info.terminal)
        .collect()
}

/// The owner's report (2026-12-06): with a shell in the panel, another tab changed the path bar
/// only. Now a new tab shows its files, and a click back shows the same shell again - announced
/// as a new view, so the window shows the terminal.
#[tokio::test]
async fn a_tab_switch_shows_the_tabs_own_files_or_terminal() {
    let (_root, engine) = engine().await;
    let first = active_tab(&engine, PanelId::Left);
    let shell = open_sh(&engine, PanelId::Left).await;
    assert_eq!(
        looks(&engine, PanelId::Left),
        (PanelView::Terminal, Some(shell))
    );

    let second = new_tab(&engine).await;
    assert_eq!(
        looks(&engine, PanelId::Left),
        (PanelView::Files, None),
        "a new tab shows its files"
    );
    assert!(sessions(&engine, PanelId::Left).is_empty(), "not its shell");

    let mut events = engine.subscribe();
    select(&engine, PanelId::Left, first).await;
    assert_eq!(
        looks(&engine, PanelId::Left),
        (PanelView::Terminal, Some(shell))
    );
    assert_eq!(sessions(&engine, PanelId::Left), [shell]);
    let changes: Vec<PanelChange> = std::iter::from_fn(|| events.try_recv().ok())
        .filter_map(|event| match event {
            EngineEvent::Panel {
                panel: PanelId::Left,
                change,
            } => Some(change),
            _ => None,
        })
        .collect();
    assert!(changes.contains(&PanelChange::Navigated), "{changes:?}");
    assert!(changes.contains(&PanelChange::View), "{changes:?}");

    select(&engine, PanelId::Left, second).await;
    assert_eq!(looks(&engine, PanelId::Left), (PanelView::Files, None));
    let session = engine.terminal_session(shell).expect("still open");
    assert!(!session.state().is_exited(), "a tab switch ends no shell");
}

/// Two tabs with a shell each: each shows its own, the terminal bar lists only its own.
#[tokio::test]
async fn two_tabs_with_a_shell_each_show_their_own() {
    let (_root, engine) = engine().await;
    let first = active_tab(&engine, PanelId::Left);
    let one = open_sh(&engine, PanelId::Left).await;
    let second = new_tab(&engine).await;
    let two = open_sh(&engine, PanelId::Left).await;
    assert_eq!(sessions(&engine, PanelId::Left), [two]);

    select(&engine, PanelId::Left, first).await;
    assert_eq!(
        looks(&engine, PanelId::Left),
        (PanelView::Terminal, Some(one))
    );
    assert_eq!(sessions(&engine, PanelId::Left), [one]);
    select(&engine, PanelId::Left, second).await;
    assert_eq!(
        looks(&engine, PanelId::Left),
        (PanelView::Terminal, Some(two))
    );
    assert_eq!(sessions(&engine, PanelId::Left), [two]);
    // `terminal.list` names every session with its tab's panel.
    let Outcome::Terminals { terminals, .. } = run(&engine, Command::ListTerminals {}).await else {
        panic!("terminals");
    };
    let listed: Vec<(TermId, PanelId, bool)> = terminals
        .iter()
        .map(|info| (info.terminal, info.panel, info.shown))
        .collect();
    assert_eq!(
        listed,
        [(one, PanelId::Left, true), (two, PanelId::Left, true)],
        "each the one its tab shows"
    );
}

/// `terminal.show` of a session in a tab the panel does not show shows that tab first.
#[tokio::test]
async fn showing_a_session_of_another_tab_shows_that_tab() {
    let (_root, engine) = engine().await;
    let first = active_tab(&engine, PanelId::Left);
    let shell = open_sh(&engine, PanelId::Left).await;
    new_tab(&engine).await;
    run(&engine, Command::ShowTerminal { terminal: shell }).await;
    assert_eq!(active_tab(&engine, PanelId::Left), first);
    assert_eq!(
        looks(&engine, PanelId::Left),
        (PanelView::Terminal, Some(shell))
    );
}

/// Waits until `terminal` is gone from the engine.
async fn until_closed(engine: &Engine, terminal: TermId) {
    for _ in 0..500 {
        if engine.terminal_session(terminal).is_none() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("{terminal:?} is still open");
}

/// Ctrl+W on a tab with a shell ends the shell, without a question; the shown tab is not
/// touched. Closing the shown tab ends its shell too and shows the neighbour's files.
#[tokio::test]
async fn closing_a_tab_ends_its_sessions() {
    let (_root, engine) = engine().await;
    let first = active_tab(&engine, PanelId::Left);
    let shell = open_sh(&engine, PanelId::Left).await;
    new_tab(&engine).await;
    run(
        &engine,
        Command::CloseTab(TabRequest {
            panel: Some(PanelId::Left),
            tab: Some(first),
        }),
    )
    .await;
    until_closed(&engine, shell).await;
    assert_eq!(looks(&engine, PanelId::Left), (PanelView::Files, None));

    let other = open_sh(&engine, PanelId::Left).await;
    new_tab(&engine).await;
    select(&engine, PanelId::Left, engine.tabs(PanelId::Left)[0].id).await;
    assert_eq!(
        looks(&engine, PanelId::Left),
        (PanelView::Terminal, Some(other))
    );
    run(&engine, Command::CloseTab(TabRequest::default())).await;
    until_closed(&engine, other).await;
    assert_eq!(looks(&engine, PanelId::Left), (PanelView::Files, None));
}

/// "Close all tabs" ends the sessions of the tabs it closes and keeps the shown tab's.
#[tokio::test]
async fn closing_all_tabs_ends_their_sessions() {
    let (_root, engine) = engine().await;
    let closed = open_sh(&engine, PanelId::Left).await;
    new_tab(&engine).await;
    let kept = open_sh(&engine, PanelId::Left).await;
    run(
        &engine,
        Command::CloseAllTabs {
            panel: Some(PanelId::Left),
            include_locked: false,
        },
    )
    .await;
    until_closed(&engine, closed).await;
    assert!(engine.terminal_session(kept).is_some(), "the shown tab's");
    assert_eq!(
        looks(&engine, PanelId::Left),
        (PanelView::Terminal, Some(kept))
    );
}

/// A tab copied to the other panel shows its files there; the shell stays with its own tab.
#[tokio::test]
async fn a_copied_tab_shows_files() {
    let (_root, engine) = engine().await;
    let shell = open_sh(&engine, PanelId::Left).await;
    let copied = expect_tabs(run(&engine, Command::CopyTabToOther(TabRequest::default())).await);
    let copy = copied.last().expect("the copy").id;
    select(&engine, PanelId::Right, copy).await;
    assert_eq!(looks(&engine, PanelId::Right), (PanelView::Files, None));
    assert!(sessions(&engine, PanelId::Right).is_empty());
    assert_eq!(
        looks(&engine, PanelId::Left),
        (PanelView::Terminal, Some(shell))
    );
}
