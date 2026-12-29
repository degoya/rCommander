//! The columns beside the panels (RC-120-39, from public pull request degoya/rCommander#27 by
//! jheaton141): which columns a width leaves room for, where Shift+Tab moves the keyboard, and
//! the docked Quick View through `apply` - armed by the first key, never at the start, making
//! way for Ctrl+Q's, following the active panel and taking Quick View's keys. The harness has
//! no layout: a test hands the row's width over as the window's sensor would.

use rc_db::Db;
use rc_engine::{
    Command, DockColumn, EngineEvent, PanelId, PanelView, VfsPath,
    settings::{EASY_VIEW_KEY, FAVORITES_COLUMN_KEY, PREVIEW_COLUMN_KEY},
    viewer::ViewMode,
};
use tempfile::TempDir;

use super::super::{QuickShown, ViewerMessage, wrap};
use super::{Columns, DockRead, KeysAt, PANELS_MIN, concerns, fitting, load, next_keys};
use crate::app::{
    Message,
    harness::{self, Harness},
};

const BOTH: Columns = Columns {
    favorites: true,
    preview: true,
    inspector: false,
};
const FAVORITES: Columns = Columns {
    favorites: true,
    preview: false,
    inspector: false,
};
const PREVIEW: Columns = Columns {
    favorites: false,
    preview: true,
    inspector: false,
};
const NONE: Columns = Columns {
    favorites: false,
    preview: false,
    inspector: false,
};

/// A row wide enough for both columns.
const WIDE: f32 = 1600.0;

/// `sub/`, then `a.txt` and `b.txt`.
fn tree() -> TempDir {
    harness::tree(&[("sub/", ""), ("a.txt", "alpha\n"), ("b.txt", "beta\n")])
}

/// A harness on `root` whose row is `width` wide and whose settings want `wanted`.
async fn standing(root: &TempDir, width: f32, wanted: Columns) -> Harness {
    let mut harness = Harness::headless(root.path()).await;
    harness.send(wrap(ViewerMessage::DockWidth(width))).await;
    harness
        .send(wrap(ViewerMessage::Dock(wanted, DockRead::All)))
        .await;
    harness
}

/// `view.toggle_preview_column` as the menu or an MCP client runs it.
async fn preview_column(harness: &mut Harness, shown: Option<bool>) {
    harness
        .app
        .engine()
        .dispatch(Command::TogglePreviewColumn { shown })
        .await
        .expect("dispatched");
    harness.settle().await;
}

fn docked(harness: &Harness) -> bool {
    harness.app.viewers.quick.as_ref().is_some_and(|q| q.docked)
}

fn floating(harness: &Harness) -> bool {
    harness
        .app
        .viewers
        .quick
        .as_ref()
        .is_some_and(|q| !q.docked)
}

fn shown(harness: &Harness) -> Option<VfsPath> {
    let quick = harness.app.viewers.quick.as_ref().expect("on");
    quick.path().cloned()
}

#[test]
fn a_column_stands_only_while_the_panels_keep_their_least_width() {
    assert_eq!(PANELS_MIN, 488.0, "two panels of 240 and the divider");
    // Both: 240 + 8 and 380 + 8 beside the panels' 488.
    assert_eq!(fitting(1124.0, 0.0, BOTH), BOTH);
    // The preview column, the wider, goes first.
    assert_eq!(fitting(1123.0, 0.0, BOTH), FAVORITES);
    assert_eq!(fitting(736.0, 0.0, BOTH), FAVORITES);
    assert_eq!(fitting(735.0, 0.0, BOTH), NONE);
    // The least window, 640 wide, less its margins: no column.
    assert_eq!(fitting(624.0, 0.0, BOTH), NONE);
    // Nothing stands before the row is measured.
    assert_eq!(fitting(0.0, 0.0, BOTH), NONE);
    // The preview column alone.
    assert_eq!(fitting(876.0, 0.0, PREVIEW), PREVIEW);
    assert_eq!(fitting(875.0, 0.0, PREVIEW), NONE);
    // The one separate tree takes its room first.
    assert_eq!(fitting(1124.0, 200.0, BOTH), FAVORITES);
    // What is not wanted never stands.
    assert_eq!(fitting(WIDE, 0.0, NONE), NONE);
    assert_eq!(fitting(WIDE, 0.0, FAVORITES), FAVORITES);
}

#[test]
fn shift_tab_runs_list_tree_preview_and_back() {
    assert_eq!(next_keys(KeysAt::List, true, true), KeysAt::Tree);
    assert_eq!(next_keys(KeysAt::Tree, true, true), KeysAt::Preview);
    assert_eq!(next_keys(KeysAt::Preview, true, true), KeysAt::List);
    assert_eq!(next_keys(KeysAt::List, false, true), KeysAt::Preview);
    assert_eq!(next_keys(KeysAt::Tree, true, false), KeysAt::List);
    // Neither: Shift+Tab stays in the list, as before.
    assert_eq!(next_keys(KeysAt::List, false, false), KeysAt::List);
}

#[tokio::test]
async fn the_switches_are_read_and_a_change_is_read_again() {
    assert!(concerns(FAVORITES_COLUMN_KEY));
    assert!(concerns(PREVIEW_COLUMN_KEY));
    assert!(!concerns("panels.tree_width"));
    let db = Db::open_in_memory().await.expect("db");
    assert_eq!(load(db.clone()).await, NONE, "off by default");
    db.set(PREVIEW_COLUMN_KEY, &true).await.expect("set");
    assert_eq!(load(db.clone()).await, PREVIEW);
    db.set(FAVORITES_COLUMN_KEY, &true).await.expect("set");
    assert_eq!(load(db.clone()).await, BOTH);
    db.set(EASY_VIEW_KEY, &true).await.expect("set");
    assert_eq!(load(db.clone()).await, NONE, "the easy view covers them");
    db.set(EASY_VIEW_KEY, &false).await.expect("set");
    assert_eq!(load(db.clone()).await, BOTH, "as they were");
    let root = tree();
    let mut harness = Harness::on_db(root.path(), db).await;
    let changed = Message::Engine(EngineEvent::SettingChanged {
        key: PREVIEW_COLUMN_KEY.to_owned(),
    });
    assert!(
        harness.app.viewer_intercept(&changed).is_some(),
        "read again"
    );
}

/// From PR #27's first test: the setting opens no Quick View at the start; the first key does,
/// in the column. Ctrl+Q shows Quick View in the other panel as in Total Commander, and closed
/// again gives the column back.
#[tokio::test]
async fn the_column_waits_for_the_first_key_and_makes_way_for_ctrl_q() {
    let root = tree();
    let mut harness = standing(&root, WIDE, BOTH).await;
    assert_eq!(harness.app.dock_shown(), BOTH);
    assert!(
        harness.app.viewers.quick.is_none(),
        "reads nothing at the start"
    );
    harness.press("ArrowDown").await;
    assert!(docked(&harness));
    assert_eq!(
        shown(&harness),
        Some(VfsPath::local(root.path().join("sub")))
    );
    harness.press("Ctrl+Q").await;
    let quick = harness.app.viewers.quick.as_ref().expect("on");
    assert!(!quick.docked, "Ctrl+Q's Quick View stands in a panel");
    assert_eq!(quick.target(), PanelId::Right);
    harness.press("Ctrl+Q").await;
    assert!(docked(&harness), "the column follows again");
    assert_eq!(
        shown(&harness),
        Some(VfsPath::local(root.path().join("sub")))
    );
}

/// From PR #27's second test: a Quick View in a panel stays there when the column is switched
/// on; the column says where it is.
#[tokio::test]
async fn a_quick_view_in_a_panel_stays_there_when_the_column_comes() {
    let root = tree();
    let mut harness = standing(&root, WIDE, NONE).await;
    harness.press("Ctrl+Q").await;
    assert!(floating(&harness));
    preview_column(&mut harness, Some(true)).await;
    assert!(harness.app.dock_shown().preview);
    assert!(floating(&harness), "Ctrl+Q's stays");
    let tokens = crate::theme::tokens(false);
    assert!(harness.app.preview_column(tokens).is_some());
    assert!(
        harness
            .app
            .quick_view_body(PanelId::Right, tokens)
            .is_some()
    );
}

/// From PR #27's third test, now through the command: off and on again, the column follows
/// again.
#[tokio::test]
async fn the_column_command_hides_and_shows_the_column_for_the_session() {
    let root = tree();
    let mut harness = standing(&root, WIDE, PREVIEW).await;
    preview_column(&mut harness, None).await;
    assert!(!harness.app.dock_shown().preview, "turned over: off");
    assert!(harness.app.viewers.quick.is_none());
    preview_column(&mut harness, Some(true)).await;
    assert!(docked(&harness), "shown by its command, it follows at once");
    assert!(harness.app.viewers.quick.as_ref().expect("on").turn > 0);
    preview_column(&mut harness, Some(false)).await;
    assert!(harness.app.viewers.quick.is_none());
    // The favorites column the same way, without a Quick View.
    harness
        .send(Message::Engine(EngineEvent::DockColumn {
            column: DockColumn::Favorites,
            shown: Some(true),
        }))
        .await;
    assert_eq!(harness.app.dock_shown(), FAVORITES);
    assert!(harness.app.viewers.quick.is_none());
}

/// From PR #27's fourth test: the docked Quick View draws in its column, not in a panel, and
/// follows the active panel.
#[tokio::test]
async fn the_docked_quick_view_has_a_column_and_follows_the_active_panel() {
    let root = tree();
    let mut harness = standing(&root, WIDE, PREVIEW).await;
    harness.press("ArrowDown").await;
    let tokens = crate::theme::tokens(false);
    assert!(harness.app.preview_column(tokens).is_some());
    assert!(harness.app.quick_view_body(PanelId::Left, tokens).is_none());
    assert!(
        harness
            .app
            .quick_view_body(PanelId::Right, tokens)
            .is_none()
    );
    harness.press("Tab").await;
    let quick = harness.app.viewers.quick.as_ref().expect("on");
    assert_eq!(quick.source, PanelId::Right, "follows the active panel");
    assert!(quick.docked);
}

#[tokio::test]
async fn a_narrow_window_takes_the_column_and_its_quick_view() {
    let root = tree();
    let mut harness = standing(&root, WIDE, BOTH).await;
    harness.press("ArrowDown").await;
    assert!(docked(&harness));
    harness.send(wrap(ViewerMessage::DockWidth(900.0))).await;
    assert_eq!(harness.app.dock_shown(), FAVORITES);
    assert!(harness.app.viewers.quick.is_none(), "reads nothing unseen");
    let tokens = crate::theme::tokens(false);
    assert!(harness.app.preview_column(tokens).is_none());
    harness.send(wrap(ViewerMessage::DockWidth(624.0))).await;
    assert_eq!(harness.app.dock_shown(), NONE);
    harness.press("ArrowDown").await;
    assert!(
        harness.app.viewers.quick.is_none(),
        "no column, nothing armed"
    );
}

/// A panel showing its terminal or its tree gives the column nothing to show.
#[tokio::test]
async fn a_terminal_or_a_tree_in_the_panel_shows_nothing() {
    let root = tree();
    let mut harness = standing(&root, WIDE, PREVIEW).await;
    harness.press("ArrowDown").await;
    assert!(shown(&harness).is_some());
    for view in [PanelView::Terminal, PanelView::Tree] {
        harness.app.pane_mut(PanelId::Left).state.view = view;
        harness.app.quick_follow();
        let quick = harness.app.viewers.quick.as_ref().expect("on");
        assert!(matches!(quick.shown, QuickShown::Nothing), "{view:?}");
        harness.app.pane_mut(PanelId::Left).state.view = PanelView::Files;
        harness.app.quick_follow();
        assert!(shown(&harness).is_some(), "back to the list");
    }
}

/// Shift+Tab gives the column Quick View's keys while it shows a file; Escape gives them back.
#[tokio::test]
async fn shift_tab_gives_the_column_quick_view_s_keys() {
    let root = tree();
    let mut harness = standing(&root, WIDE, PREVIEW).await;
    harness.press("ArrowDown").await;
    // On `sub`: no file, no stop.
    harness.press("Shift+Tab").await;
    assert!(!harness.app.viewers.dock.keys);
    harness.press("ArrowDown").await;
    assert_eq!(
        shown(&harness),
        Some(VfsPath::local(root.path().join("a.txt")))
    );
    harness.press("Shift+Tab").await;
    assert!(harness.app.viewers.dock.keys);
    // 3 is the hex view of Quick View, and the cursor stays.
    harness.press("3").await;
    let quick = harness.app.viewers.quick.as_ref().expect("on");
    let QuickShown::File(lister) = &quick.shown else {
        panic!("a file");
    };
    assert_eq!(lister.mode, ViewMode::Hex);
    harness.press("ArrowDown").await;
    assert_eq!(
        shown(&harness),
        Some(VfsPath::local(root.path().join("a.txt")))
    );
    harness.press("Escape").await;
    assert!(!harness.app.viewers.dock.keys, "back to the list");
    assert!(docked(&harness), "the column stays");
    // Shift+Tab and Tab give them back too.
    harness.press("Shift+Tab").await;
    harness.press("Shift+Tab").await;
    assert!(!harness.app.viewers.dock.keys);
    harness.press("Shift+Tab").await;
    harness.press("Tab").await;
    assert!(!harness.app.viewers.dock.keys);
}
