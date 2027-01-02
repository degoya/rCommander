use rc_engine::{
    Command, ConnectionId, CredentialId, FolderId, MoveConnectionRequest, MoveFolderRequest,
};

use crate::app::connections::TreeItem;

use rcubes::tree::Spot;

use super::plan;
use crate::app::connections::{arrange::Move, tree_fixture::state};

const WORK: TreeItem = TreeItem::Folder(FolderId(1));
const HOME: TreeItem = TreeItem::Folder(FolderId(2));
const DB: TreeItem = TreeItem::Folder(FolderId(3));
const WEB: TreeItem = TreeItem::Connection(ConnectionId(1));
const API: TreeItem = TreeItem::Connection(ConnectionId(4));
const PG: TreeItem = TreeItem::Connection(ConnectionId(2));
const NAS: TreeItem = TreeItem::Connection(ConnectionId(3));
const JUMP: TreeItem = TreeItem::Connection(ConnectionId(5));
const KEY: TreeItem = TreeItem::Credential(CredentialId(7));

fn folder(id: i64, parent: Option<i64>, to: Option<i64>) -> Option<Move> {
    Some(Move {
        command: Command::MoveFolder(MoveFolderRequest {
            id: FolderId(id),
            parent_id: parent.map(FolderId),
            sort_order: to,
        }),
        open: parent.map(FolderId),
    })
}

fn connection(id: i64, parent: Option<i64>, to: Option<i64>) -> Option<Move> {
    Some(Move {
        command: Command::MoveConnection(MoveConnectionRequest {
            id: ConnectionId(id),
            folder_id: parent.map(FolderId),
            sort_order: to,
        }),
        open: parent.map(FolderId),
    })
}

/// Into `parent`, before `before`.
fn spot(parent: Option<TreeItem>, before: Option<TreeItem>) -> Spot<TreeItem> {
    Spot { parent, before }
}

#[test]
fn before_and_after_a_row_of_the_same_kind() {
    let tree = state();
    assert_eq!(
        plan(&tree, JUMP, &spot(None, Some(NAS))),
        connection(5, None, Some(0))
    );
    // Behind `jump` comes the credential: the end of the connections.
    assert_eq!(
        plan(&tree, NAS, &spot(None, Some(KEY))),
        connection(3, None, None)
    );
    // Into another level, between its rows.
    assert_eq!(
        plan(&tree, PG, &spot(Some(WORK), Some(API))),
        connection(2, Some(1), Some(1))
    );
    assert_eq!(
        plan(&tree, HOME, &spot(None, Some(WORK))),
        folder(2, None, Some(0))
    );
}

#[test]
fn into_a_folder_is_its_end() {
    let tree = state();
    assert_eq!(
        plan(&tree, WEB, &spot(Some(HOME), None)),
        connection(1, Some(2), None)
    );
    assert_eq!(
        plan(&tree, HOME, &spot(Some(DB), None)),
        folder(2, Some(3), None)
    );
}

/// Beside a row of another kind a node goes to its own kind's edge of that level.
#[test]
fn a_wrong_kind_goes_to_its_group_s_edge() {
    let tree = state();
    // A connection before a folder: the first of the connections.
    assert_eq!(
        plan(&tree, JUMP, &spot(None, Some(WORK))),
        connection(5, None, Some(0))
    );
    assert_eq!(
        plan(&tree, PG, &spot(None, Some(HOME))),
        connection(2, None, Some(0))
    );
    // A folder before a connection: the end of the folders.
    assert_eq!(
        plan(&tree, DB, &spot(None, Some(JUMP))),
        folder(3, None, None)
    );
    // A connection before a credential: the end of the connections.
    assert_eq!(
        plan(&tree, WEB, &spot(None, Some(KEY))),
        connection(1, None, None)
    );
}

#[test]
fn below_the_last_row_is_the_end_of_the_root() {
    let tree = state();
    assert_eq!(
        plan(&tree, PG, &spot(None, None)),
        connection(2, None, None)
    );
    assert_eq!(plan(&tree, DB, &spot(None, None)), folder(3, None, None));
    assert_eq!(
        plan(&tree, KEY, &spot(Some(HOME), None)),
        Some(Move {
            command: Command::MoveCredential {
                id: CredentialId(7),
                folder_id: Some(FolderId(2)),
            },
            open: Some(FolderId(2)),
        })
    );
}

/// A drop that changes nothing, would put a folder into itself, or goes into what is no folder,
/// is no move.
#[test]
fn no_move_into_itself_to_where_it_is_or_into_a_server() {
    let tree = state();
    assert_eq!(plan(&tree, WORK, &spot(Some(WORK), None)), None);
    assert_eq!(plan(&tree, WORK, &spot(Some(DB), None)), None);
    assert_eq!(plan(&tree, WORK, &spot(Some(WORK), Some(DB))), None);
    assert_eq!(plan(&tree, NAS, &spot(None, Some(JUMP))), None);
    assert_eq!(plan(&tree, NAS, &spot(Some(JUMP), None)), None);
    assert_eq!(
        plan(&tree, JUMP, &spot(None, None)),
        None,
        "the root's last already"
    );
    assert_eq!(plan(&tree, HOME, &spot(None, Some(NAS))), None);
    assert_eq!(
        plan(&tree, KEY, &spot(None, None)),
        None,
        "a credential at the root"
    );
}
