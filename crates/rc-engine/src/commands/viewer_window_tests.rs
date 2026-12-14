use tempfile::TempDir;

use crate::test_support;
use crate::{
    Command, CommandClass, CursorTarget, DockColumn, EngineEvent, FavoritesSection, PanelId,
    VfsPath,
};

fn tree() -> TempDir {
    test_support::tree(&[("sub/", ""), ("notes.txt", "hello\n")])
}

#[tokio::test]
async fn f3_announces_the_file_under_the_cursor_for_its_panel() {
    let root = tree();
    let engine = test_support::headless(root.path()).await;
    engine
        .dispatch(Command::SetCursor {
            panel: Some(PanelId::Right),
            target: CursorTarget::Name("notes.txt".into()),
        })
        .await
        .expect("cursor");
    let mut events = engine.subscribe();
    engine
        .dispatch(Command::ViewFile {
            panel: Some(PanelId::Right),
            path: None,
        })
        .await
        .expect("announces");
    assert_eq!(
        events.try_recv().ok(),
        Some(EngineEvent::ViewFile {
            panel: PanelId::Right,
            path: VfsPath::local(root.path().join("notes.txt")),
            files: crate::ListerFiles::Panel,
        })
    );
}

#[tokio::test]
async fn a_named_file_is_resolved_against_the_panel_and_opens_for_viewing() {
    let root = tree();
    let engine = test_support::headless(root.path()).await;
    let mut events = engine.subscribe();
    engine
        .dispatch(Command::ViewFile {
            panel: None,
            path: Some("notes.txt".into()),
        })
        .await
        .expect("announces");
    let Ok(EngineEvent::ViewFile { path, .. }) = events.try_recv() else {
        panic!("a view event");
    };
    let window = engine.open_for_view(&path).await.expect("opens");
    assert_eq!(window.size(), 6);
}

#[tokio::test]
async fn a_directory_is_refused_and_nothing_is_announced() {
    let root = tree();
    let engine = test_support::headless(root.path()).await;
    let mut events = engine.subscribe();
    let error = engine
        .dispatch(Command::ViewFile {
            panel: None,
            path: Some("sub".into()),
        })
        .await
        .expect_err("a directory");
    assert_eq!(error.code(), "is_a_directory");
    assert!(events.try_recv().is_err());
}

#[tokio::test]
async fn ctrl_q_announces_the_quick_view_of_the_panel() {
    let root = tree();
    let engine = test_support::headless(root.path()).await;
    let mut events = engine.subscribe();
    engine
        .dispatch(Command::ToggleQuickView {
            panel: Some(PanelId::Left),
        })
        .await
        .expect("announces");
    assert_eq!(
        events.try_recv().ok(),
        Some(EngineEvent::QuickView {
            panel: PanelId::Left
        })
    );
}

#[test]
fn both_read_from_the_keymap_spelling() {
    let view: Command =
        serde_json::from_str(r#"{"command":"view.open","params":{}}"#).expect("view.open");
    assert_eq!(
        view,
        Command::ViewFile {
            panel: None,
            path: None
        }
    );
    let quick: Command =
        serde_json::from_str(r#"{"command":"panel.toggle_quick_view","params":{}}"#)
            .expect("quick view");
    assert_eq!(quick, Command::ToggleQuickView { panel: None });
}

/// RC-120-39: each column's command announces the column and what is asked; the window keeps
/// which columns show, so the answer is the active panel's.
#[tokio::test]
async fn the_column_commands_announce_their_column() {
    let root = tree();
    let engine = test_support::headless(root.path()).await;
    let mut events = engine.subscribe();
    let shown = engine
        .dispatch(Command::ToggleFavoritesColumn { shown: Some(true) })
        .await
        .expect("announces");
    assert!(matches!(shown, crate::Outcome::Panel(_)));
    assert_eq!(
        events.try_recv().ok(),
        Some(EngineEvent::DockColumn {
            column: DockColumn::Favorites,
            shown: Some(true)
        })
    );
    engine
        .dispatch(Command::TogglePreviewColumn { shown: None })
        .await
        .expect("announces");
    assert_eq!(
        events.try_recv().ok(),
        Some(EngineEvent::DockColumn {
            column: DockColumn::Preview,
            shown: None
        })
    );
    let turned: Command =
        serde_json::from_str(r#"{"command":"view.toggle_preview_column","params":{}}"#)
            .expect("the keymap's spelling");
    assert_eq!(turned, Command::TogglePreviewColumn { shown: None });
    assert_eq!(turned.spec().class, CommandClass::Read);
}

/// The sections' commands announce the section and what is asked; the window keeps the folds and
/// the order, so the answer is the active panel's.
#[tokio::test]
async fn the_favorites_commands_announce_their_section() {
    let root = tree();
    let engine = test_support::headless(root.path()).await;
    let mut events = engine.subscribe();
    let folded = engine
        .dispatch(Command::FavoritesFold {
            section: FavoritesSection::Shares,
            folded: Some(true),
        })
        .await
        .expect("announces");
    assert!(matches!(folded, crate::Outcome::Panel(_)));
    assert_eq!(
        events.try_recv().ok(),
        Some(EngineEvent::FavoritesFold {
            section: FavoritesSection::Shares,
            folded: Some(true)
        })
    );
    engine
        .dispatch(Command::FavoritesMove {
            section: FavoritesSection::Shares,
            before: None,
        })
        .await
        .expect("announces");
    assert_eq!(
        events.try_recv().ok(),
        Some(EngineEvent::FavoritesMove {
            section: FavoritesSection::Shares,
            before: None
        })
    );
}

#[test]
fn the_favorites_commands_read_their_section_by_name_and_refuse_another() {
    let fold: Command = serde_json::from_str(
        r#"{"command":"view.favorites_fold","params":{"section":"connections"}}"#,
    )
    .expect("a section");
    assert_eq!(
        fold,
        Command::FavoritesFold {
            section: FavoritesSection::Connections,
            folded: None
        }
    );
    assert_eq!(fold.spec().class, CommandClass::Read);
    let moved: Command = serde_json::from_str(
        r#"{"command":"view.favorites_move","params":{"section":"shares","before":"favorites"}}"#,
    )
    .expect("two sections");
    assert_eq!(
        moved,
        Command::FavoritesMove {
            section: FavoritesSection::Shares,
            before: Some(FavoritesSection::Favorites)
        }
    );
    for unknown in [
        r#"{"command":"view.favorites_fold","params":{"section":"drives"}}"#,
        r#"{"command":"view.favorites_move","params":{"section":"shares","before":"nowhere"}}"#,
        r#"{"command":"view.favorites_fold","params":{}}"#,
    ] {
        let refused = serde_json::from_str::<Command>(unknown).expect_err(unknown);
        assert!(!refused.to_string().is_empty(), "{unknown}");
    }
}
