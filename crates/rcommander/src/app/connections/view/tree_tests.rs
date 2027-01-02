use iced::Point;
use rc_engine::ConnectionId;

use super::{buttons, side};
use crate::{
    app::{
        connections::{
            ConnMsg, ConnectionManager, RdmImportMsg, import::ImportMsg, tree_edit::TreeMsg,
            tree_fixture::state,
        },
        field_walk::scroll_probe,
    },
    theme,
};

/// The ssh_config and Remote Desktop Manager imports are under the tree (RC-050-11); Total
/// Commander's moved to the settings (RC-050-10).
#[test]
fn the_tree_offers_the_ssh_config_import_and_not_total_commanders() {
    let buttons = buttons(false, false);
    assert!(
        buttons
            .iter()
            .any(|(_, _, message)| matches!(message, ConnMsg::Import(ImportMsg::Open)))
    );
    assert!(
        buttons
            .iter()
            .any(|(_, _, message)| matches!(message, ConnMsg::RdmImport(RdmImportMsg::Open)))
    );
    assert!(
        !buttons
            .iter()
            .any(|(_, _, message)| matches!(message, ConnMsg::TcImport(_)))
    );
}

/// A new shared credential is a button only while the setting offers them (RC-050-12).
#[test]
fn a_new_credential_is_offered_with_the_setting() {
    let offered = |on: bool| {
        buttons(on, false)
            .iter()
            .any(|(_, _, message)| matches!(message, ConnMsg::NewCredential))
    };
    assert!(offered(true));
    assert!(!offered(false));
}

/// The page of the sources' addresses is a button only while a source needs one (RC-130-11).
#[test]
fn the_secret_sources_are_offered_while_one_needs_an_address() {
    let offered = |on: bool| {
        buttons(false, on)
            .iter()
            .any(|(_, _, message)| matches!(message, ConnMsg::SourceAccess(_)))
    };
    assert!(offered(true));
    assert!(!offered(false));
}

/// A new proxy is always offered: no setting stands before it (RC-130-76).
#[test]
fn a_new_proxy_is_always_offered() {
    assert!(
        buttons(false, false)
            .iter()
            .any(|(_, _, message)| matches!(message, ConnMsg::NewProxy))
    );
}

/// The tree stays where it was scrolled to when its context menu opens and when it closes
/// (RC-130-108).
#[tokio::test]
async fn the_menu_leaves_the_tree_where_it_was_scrolled_to() {
    let mut manager = ConnectionManager {
        tree: state(),
        ..ConnectionManager::default()
    };
    let one = manager.tree.tree.connections[0].clone();
    for id in 100..200 {
        let mut more = one.clone();
        more.id = ConnectionId(id);
        manager.tree.tree.connections.push(more);
    }
    let tokens = theme::tokens(false);
    let at = Point::new(200.0, 300.0);
    let (tree, scrolled) = scroll_probe::scrolled(|| side(&manager, tokens), at).await;

    drop(manager.open_menu());
    manager.menu_message(TreeMsg::Placed(Some(Point::new(20.0, 60.0))));
    let (tree, offset) = scroll_probe::next(side(&manager, tokens), tree).await;
    assert_eq!(offset, scrolled, "opened");

    manager.menu_message(TreeMsg::MenuClose);
    let (_, offset) = scroll_probe::next(side(&manager, tokens), tree).await;
    assert_eq!(offset, scrolled, "closed");
}
