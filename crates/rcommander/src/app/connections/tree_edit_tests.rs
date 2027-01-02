//! The toolbar, the context menu and the keys of RC-100-63: on a tree of their own (`tree_fixture`)
//! what each action can do, and through `apply` and a real engine what the keys do to the stored
//! tree.

use rc_engine::{
    Chord, Command, ConnectionDraft, ConnectionId, ConnectionTree, CredentialId, FolderId,
    MoveFolderRequest, Outcome,
};

use iced::Point;
use rcubes::{list::Event, tree::Spot};

use crate::app::connections::TreeItem;

use super::{TreeAction, TreeMsg};
use crate::app::{
    Effect,
    connections::{
        ConnJob, ConnectionManager,
        jobs::Then,
        tree_fixture::{click, state},
    },
    harness::{Harness, Window},
};

use crate::{app::connections::view::TREE_SCROLL_ID, theme::cubes::lists::TREE_ROW};

const WORK: TreeItem = TreeItem::Folder(FolderId(1));
const HOME: TreeItem = TreeItem::Folder(FolderId(2));
const WEB: TreeItem = TreeItem::Connection(ConnectionId(1));
const KEY: TreeItem = TreeItem::Credential(CredentialId(7));

/// A manager on the fixture's tree with the cursor on `at`.
fn manager(at: TreeItem) -> ConnectionManager {
    let mut manager = ConnectionManager {
        tree: state(),
        ..ConnectionManager::default()
    };
    manager.tree.cursor = Some(at);
    manager
}

/// The toolbar's buttons that can run, in its order.
fn enabled(manager: &ConnectionManager) -> Vec<TreeAction> {
    TreeAction::TOOLBAR
        .into_iter()
        .filter(|action| manager.can(*action))
        .collect()
}

/// The one command `effects` run for the manager.
fn command(effects: &[Effect]) -> (Then, Command) {
    match effects {
        [Effect::Connections(ConnJob::Run(then, command))] => (*then, (**command).clone()),
        other => panic!("one command, got {} effects", other.len()),
    }
}

/// The toolbar greys out what cannot run on the node at the cursor.
#[test]
fn the_toolbar_offers_what_the_node_at_the_cursor_allows() {
    use TreeAction::{Delete, Down, Indent, Outdent, Rename, Star, Up};
    assert_eq!(
        enabled(&manager(WORK)),
        [Rename, Down, Star, Delete],
        "the first top-level folder"
    );
    assert_eq!(enabled(&manager(HOME)), [Rename, Up, Indent, Star, Delete]);
    assert_eq!(
        enabled(&manager(WEB)),
        [Rename, Down, Outdent, Indent, Star, Delete]
    );
    // A credential keeps its order by name and has no star.
    assert_eq!(enabled(&manager(KEY)), [Rename, Indent, Delete]);
    assert!(manager(WEB).can(TreeAction::Duplicate));
    assert!(!manager(WORK).can(TreeAction::Duplicate));
    assert!(manager(KEY).can(TreeAction::NewFolder));
}

#[test]
fn a_button_runs_the_move_and_the_cursor_stays_on_the_node() {
    let mut manager = manager(HOME);
    let effects = manager.on_tree(TreeMsg::Action(TreeAction::Up));
    assert_eq!(
        command(&effects),
        (
            Then::Select,
            Command::MoveFolder(MoveFolderRequest {
                id: FolderId(2),
                parent_id: None,
                sort_order: Some(0),
            })
        )
    );
    assert_eq!(manager.tree.cursor, Some(HOME));
    // Greyed out: nothing runs.
    let mut first = self::manager(WORK);
    assert!(first.on_tree(TreeMsg::Action(TreeAction::Up)).is_empty());
}

/// Space or the star on a folder switches its button in the drive bar; it shows at once.
#[test]
fn the_star_of_a_folder_switches_its_drive_bar_button() {
    let mut manager = manager(HOME);
    let effects = manager.act(TreeAction::Star);
    assert_eq!(
        command(&effects),
        (
            Then::Drives,
            Command::SetFolderFavourite {
                id: FolderId(2),
                favourite: false,
            }
        )
    );
    assert!(!manager.tree.on_bar(FolderId(2)));
    let effects = manager.act(TreeAction::Star);
    assert!(matches!(
        command(&effects).1,
        Command::SetFolderFavourite {
            favourite: true,
            ..
        }
    ));
    assert!(manager.tree.on_bar(FolderId(2)));
}

fn key(manager: &mut ConnectionManager, keys: &str) -> Vec<Effect> {
    let chord: Chord = keys.parse().expect("a chord");
    manager.key(&chord, false)
}

/// Shift+F10, the menu key and a right click open the menu, whose keys are its own; Escape as F10
/// sends it closes the menu, not the manager.
#[test]
fn the_context_menu_opens_and_closes() {
    let mut manager = manager(HOME);
    for keys in ["Shift+F10", "ContextMenu"] {
        key(&mut manager, keys);
        assert!(manager.edit.menu.is_some(), "{keys}");
        assert!(key(&mut manager, "F2").is_empty(), "the menu has the keys");
        key(&mut manager, "Escape");
        assert_eq!(manager.edit.menu, None);
        assert!(!manager.close, "Escape closed the menu, not the manager");
    }
    manager.on_list(Event::Menu {
        key: HOME,
        at: iced::Point::ORIGIN,
    });
    let at = Some(iced::Point::new(10.0, 20.0));
    manager.on_tree(TreeMsg::Placed(at));
    assert_eq!(manager.edit.menu.as_ref().map(|menu| menu.at), Some(at));
    let effects = manager.on_tree(TreeMsg::Action(TreeAction::Rename));
    assert_eq!(manager.edit.menu, None);
    assert_eq!(effects.len(), 1, "Rename: the name has the keys");
}

/// The keys of the toolbar's actions in the tree.
#[test]
fn ctrl_and_the_arrows_arrange_the_tree() {
    let mut manager = manager(WEB);
    let (_, down) = command(&key(&mut manager, "Ctrl+ArrowDown"));
    assert!(matches!(down, Command::MoveConnection(ref r) if r.sort_order == Some(1)));
    let (_, out) = command(&key(&mut manager, "Ctrl+ArrowLeft"));
    assert!(matches!(out, Command::MoveConnection(ref r) if r.folder_id.is_none()));
    let (_, into) = command(&key(&mut manager, "Ctrl+ArrowRight"));
    assert!(matches!(into, Command::MoveConnection(ref r) if r.folder_id == Some(FolderId(4))));
    assert!(
        key(&mut manager, "Ctrl+ArrowUp").is_empty(),
        "the first connection"
    );
}

/// A drag moves the node to the spot the tree names, and the cursor goes along.
#[test]
fn a_drag_moves_the_node_to_its_spot() {
    let nas = TreeItem::Connection(ConnectionId(3));
    let mut manager = manager(WORK);
    let mut drag = |parent, before| {
        let keys = vec![nas];
        let spot = Spot { parent, before };
        let effects = manager.on_list(Event::Nest { keys, spot });
        (effects, manager.tree.cursor)
    };
    let (effects, cursor) = drag(Some(WORK), Some(WEB));
    let (then, moved) = command(&effects);
    assert_eq!(then, Then::Select);
    assert!(matches!(
        moved,
        Command::MoveConnection(ref request)
            if request.folder_id == Some(FolderId(1)) && request.sort_order == Some(0)
    ));
    assert_eq!(cursor, Some(nas));

    let (effects, _) = drag(Some(HOME), None);
    assert!(matches!(
        command(&effects).1,
        Command::MoveConnection(ref request) if request.folder_id == Some(FolderId(2))
    ));
    assert!(drag(Some(WEB), None).0.is_empty(), "a server holds nothing");
}

/// A click on a folder's sign folds it and leaves the cursor; a click on a row takes it there.
#[test]
fn a_sign_folds_and_a_row_takes_the_cursor() {
    let mut manager = manager(HOME);
    manager.on_list(Event::Turn {
        key: WORK,
        open: false,
    });
    assert!(!manager.tree.is_open(FolderId(1)));
    assert_eq!(manager.tree.cursor, Some(HOME));
    drop(manager.message(click(WORK)));
    assert_eq!(manager.tree.cursor, Some(WORK));
    manager.on_list(Event::Open(WORK));
    assert!(manager.tree.is_open(FolderId(1)), "a double click opens");
}

/// The mouse through the real widgets: a server dragged onto a folder goes into it, one dragged
/// below the rows back to the root; a press on the folder's sign folds it.
#[tokio::test]
async fn the_mouse_drags_and_folds() {
    let (_root, mut harness) = Harness::temp_with_db().await;
    for command in [
        Command::CreateFolder {
            parent_id: None,
            name: "a".into(),
        },
        Command::CreateConnection {
            folder_id: None,
            connection: ConnectionDraft::new("x", "example.org"),
        },
    ] {
        let made = harness.app.engine().dispatch(command).await;
        made.expect("made");
    }
    harness.press("Ctrl+F").await;
    harness.settle().await;
    let mut window = Window::new().await;
    let list = window.bounds(&harness, TREE_SCROLL_ID.into());
    let list = list.expect("the tree's list");
    // The middle of a row, right of its name.
    let row = |at: f32| Point::new(list.x + 100.0, list.y + (at + 0.5) * TREE_ROW);
    for (from, to, inside) in [(1.0, 0.0, 1), (1.0, 3.0, 0)] {
        window.button(&mut harness, row(from), true).await;
        window.point(&mut harness, row((from + to) / 2.0)).await;
        window.button(&mut harness, row(to), false).await;
        harness.settle().await;
        let stored = tree(&harness).await;
        assert_eq!(stored.folders[0].connections.len(), inside);
    }
    let sign = Point::new(list.x + 18.0, row(0.0).y);
    window.button(&mut harness, sign, true).await;
    window.button(&mut harness, sign, false).await;
    let manager = harness.app.connections.as_ref().expect("open");
    let TreeItem::Folder(a) = manager.tree.rows()[0].item else {
        panic!("the folder comes first");
    };
    assert!(!manager.tree.is_open(a));
}

async fn tree(harness: &Harness) -> ConnectionTree {
    match harness
        .app
        .engine()
        .dispatch(Command::ListConnections)
        .await
        .expect("the tree")
    {
        Outcome::ConnectionTree { tree } => tree,
        other => panic!("the tree, got {other:?}"),
    }
}

fn names(tree: &ConnectionTree) -> Vec<&str> {
    tree.folders
        .iter()
        .map(|node| node.folder.name.as_str())
        .chain(tree.connections.iter().map(|c| c.name.as_str()))
        .collect()
}

/// The acceptance path by the keyboard alone against a real engine: Ctrl+Down, Ctrl+Right and
/// Ctrl+Left store the new order and nesting, Space takes a folder off the drive bar, the menu
/// opens and closes.
#[tokio::test]
async fn the_keyboard_alone_arranges_the_stored_tree() {
    let (_root, mut harness) = Harness::temp_with_db().await;
    for name in ["a", "b"] {
        let command = Command::CreateFolder {
            parent_id: None,
            name: name.into(),
        };
        harness
            .app
            .engine()
            .dispatch(command)
            .await
            .expect("folder");
    }
    let command = Command::CreateConnection {
        folder_id: None,
        connection: ConnectionDraft::new("x", "example.org"),
    };
    harness
        .app
        .engine()
        .dispatch(command)
        .await
        .expect("connection");
    harness.press("Ctrl+F").await;
    harness.settle().await;
    harness.press("Home").await;

    harness.press("Ctrl+ArrowDown").await;
    harness.settle().await;
    assert_eq!(names(&tree(&harness).await), ["b", "a", "x"]);

    harness.press("Ctrl+ArrowRight").await;
    harness.settle().await;
    let stored = tree(&harness).await;
    assert_eq!(names(&stored), ["b", "x"]);
    assert_eq!(stored.folders[0].folders[0].folder.name, "a");

    harness.press("Ctrl+ArrowLeft").await;
    harness.settle().await;
    let stored = tree(&harness).await;
    assert_eq!(
        names(&stored),
        ["b", "a", "x"],
        "right behind the folder it left"
    );
    let a = stored.folders[1].folder.id;

    harness.press("Space").await;
    harness.settle().await;
    assert_eq!(
        tree(&harness).await.bar_folders,
        [stored.folders[0].folder.id]
    );
    assert!(
        !harness
            .app
            .connections
            .as_ref()
            .expect("open")
            .tree
            .on_bar(a)
    );

    harness.press("Shift+F10").await;
    let open = |harness: &Harness| {
        harness
            .app
            .connections
            .as_ref()
            .is_some_and(|manager| manager.edit.menu.is_some())
    };
    assert!(open(&harness));
    harness.press("Escape").await;
    assert!(!open(&harness));
    assert!(harness.app.connections.is_some(), "the manager stays");
}
