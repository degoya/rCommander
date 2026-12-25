//! The new addresses that wait for the person (RC-130-84): shown at the connection and at its
//! source, one or several taken over as they were shown, a changed one said and read anew.

use rc_engine::{
    Command, ConnectionId, EngineEvent, Outcome,
    inventory::{AddressMove, HeldAddress, InventoryOutcome, InventorySourceId, SeenAddress},
};

use super::{moved_text, shown_address};
use crate::{
    app::{
        Effect, Message,
        connections::{
            ConnMsg, ConnectionManager,
            jobs::{ConnJob, Then},
            tree_fixture::state,
        },
        harness::Harness,
    },
    i18n::t,
};

fn held(connection: i64, source: i64) -> HeldAddress {
    HeldAddress {
        source: InventorySourceId(source),
        since: "2026-12-25T10:00:00.000Z".into(),
        address: AddressMove {
            connection: ConnectionId(connection),
            name: format!("host-{connection}"),
            host: "old.lan".into(),
            port: 22,
            new_host: format!("new-{connection}.lan"),
            new_port: 2222,
        },
    }
}

fn manager() -> ConnectionManager {
    let mut manager = ConnectionManager {
        tree: state(),
        ..ConnectionManager::default()
    };
    manager.tree.tree.held = vec![held(1, 1), held(3, 1), held(5, 2)];
    manager
}

fn answer(taken: Vec<ConnectionId>, changed: usize) -> ConnMsg {
    let outcome = InventoryOutcome::TakenOver { taken, changed };
    ConnMsg::Answer(
        Then::TakenOver,
        Box::new(Ok(Outcome::Inventory(Box::new(outcome)))),
    )
}

#[test]
fn an_address_shows_at_its_connection_and_at_its_source() {
    let manager = manager();
    let shown = manager.held_address(ConnectionId(3)).expect("one waits");
    assert_eq!(
        moved_text(&shown.address),
        "host-3: old.lan:22 \u{2192} new-3.lan:2222"
    );
    assert!(manager.held_address(ConnectionId(2)).is_none());
    assert_eq!(manager.held_of(InventorySourceId(1)).len(), 2);
    assert_eq!(manager.held_of(InventorySourceId(2)).len(), 1);
    assert!(manager.held_of(InventorySourceId(3)).is_empty());
    assert_eq!(shown_address("2001:db8::5", 22), "[2001:db8::5]:22");
}

/// The command carries the addresses as shown; a second click finds nothing to take over.
#[test]
fn the_addresses_are_taken_over_as_shown() {
    let mut manager = manager();
    let seen: Vec<SeenAddress> = manager
        .held_of(InventorySourceId(1))
        .into_iter()
        .map(SeenAddress::from)
        .collect();
    let effects = manager.message(ConnMsg::TakeOver(seen));
    let [Effect::Connections(ConnJob::Run(Then::TakenOver, command))] = effects.as_slice() else {
        panic!("one command");
    };
    let Command::TakeOverAddresses { addresses } = command.as_ref() else {
        panic!("addresses to take over");
    };
    assert_eq!(addresses.len(), 2);
    assert_eq!(addresses[1].connection, ConnectionId(3));
    assert_eq!(addresses[1].host, "new-3.lan");
    assert_eq!(addresses[1].port, 2222);
    assert!(manager.held_of(InventorySourceId(1)).is_empty());
    assert_eq!(manager.held_of(InventorySourceId(2)).len(), 1);
    assert!(manager.message(ConnMsg::TakeOver(Vec::new())).is_empty());
}

/// The answer says what became of them and reads the tree again, which shows a changed one anew.
#[test]
fn the_answer_is_said_and_the_tree_read_again() {
    let mut manager = manager();
    let reads = |effects: &[Effect]| {
        matches!(
            effects,
            [Effect::Connections(ConnJob::Run(Then::Tree, command))]
                if **command == Command::ListConnections
        )
    };
    let effects = manager.message(answer(vec![ConnectionId(1), ConnectionId(3)], 0));
    assert!(reads(&effects));
    let done = t!("inventory.taken_over", count = 2);
    assert_eq!(manager.note, Some((done, false)));
    let effects = manager.message(answer(Vec::new(), 1));
    assert!(reads(&effects));
    let changed = t!("inventory.held_changed", count = 1);
    assert_eq!(manager.note, Some((changed, true)));
}

/// The notice is one quiet line that names no server.
#[tokio::test]
async fn a_held_address_is_said_in_the_status_bar() {
    let (_root, mut harness) = Harness::temp().await;
    let held = EngineEvent::AddressesHeld { count: 2 };
    harness.send(Message::Engine(held)).await;
    let notice = t!("inventory.held_notice", count = 2);
    assert_eq!(harness.app.info, Some(notice));
    assert!(harness.app.connections.is_none());
}
