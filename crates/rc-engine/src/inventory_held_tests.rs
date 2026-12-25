//! The addresses a sync holds back (RC-130-84), over the test inventory of `inventory_tests.rs`:
//! the schedule and an agent keep the address a stored secret goes to or through, the window
//! hears of it once, and only the person takes it over.

use jiff::{SignedDuration, Timestamp};

use super::{InventoryOutcome, InventoryReport, Setup, two_hosts};
use crate::{
    Command, ConnectionDraft, ConnectionId, ConnectionPatch, EngineError, EngineEvent, Outcome,
    SecretKind,
    inventory::{HeldAddress, SeenAddress},
};

impl Setup {
    /// A synced source whose two connections are at another port than the inventory says, the
    /// first one with a stored password: `(with the password, without)`.
    async fn moved() -> (Self, ConnectionId, ConnectionId) {
        let setup = Self::new(&two_hosts()).await;
        setup.refresh(false).await;
        let links = setup.db.inventory_links().await.expect("links");
        let (with, without) = (links[0].connection, links[1].connection);
        setup.store_secret(with).await;
        for id in [with, without] {
            setup.move_away(id).await;
        }
        (setup, with, without)
    }

    async fn store_secret(&self, id: ConnectionId) {
        self.db
            .set_connection_secret(id, SecretKind::Password, Some(b"ciphertext".as_slice()))
            .await
            .expect("a stored secret");
    }

    /// As if the inventory had said another port before.
    async fn move_away(&self, id: ConnectionId) {
        let patch = ConnectionPatch {
            port: Some(4022),
            ..ConnectionPatch::default()
        };
        let changed = self.db.update_connection(id, &patch).await;
        changed.expect("another port");
    }

    /// The schedule two hours from now: every source is due.
    async fn schedule(&self) {
        let later = Timestamp::now() + SignedDuration::from_hours(2);
        assert_eq!(self.engine.run_inventories_due_at(later).await, 1);
    }

    async fn port(&self, id: ConnectionId) -> u16 {
        self.db.connection(id).await.expect("a connection").port
    }

    /// What the window's tree says is held.
    async fn held(&self) -> Vec<HeldAddress> {
        match self.engine.dispatch(Command::ListConnections).await {
            Ok(Outcome::ConnectionTree { tree }) => tree.held,
            other => panic!("the tree, got {other:?}"),
        }
    }

    async fn take_over(&self, addresses: Vec<SeenAddress>) -> (Vec<ConnectionId>, usize) {
        let answer = self
            .engine
            .dispatch(Command::TakeOverAddresses { addresses })
            .await;
        let Ok(Outcome::Inventory(outcome)) = answer else {
            panic!("an inventory outcome");
        };
        let InventoryOutcome::TakenOver { taken, changed } = *outcome else {
            panic!("addresses taken over");
        };
        (taken, changed)
    }

    async fn agents_sync(&self) -> InventoryReport {
        let synced = self
            .engine
            .dispatch_mcp(Command::RefreshInventory {
                source: self.source,
                preview: false,
            })
            .await;
        let Ok(Outcome::Inventory(outcome)) = synced else {
            panic!("a sync");
        };
        let InventoryOutcome::Synced(report) = *outcome else {
            panic!("a report");
        };
        report
    }
}

fn seen(held: &[HeldAddress]) -> Vec<SeenAddress> {
    held.iter().map(SeenAddress::from).collect()
}

/// How many addresses the window was told of, once per notice.
fn notices(events: &mut tokio::sync::broadcast::Receiver<EngineEvent>) -> Vec<usize> {
    let mut told = Vec::new();
    while let Ok(event) = events.try_recv() {
        if let EngineEvent::AddressesHeld { count } = event {
            told.push(count);
        }
    }
    told
}

/// The schedule moves the connection without a secret and holds the other one's address; the
/// window is told once, however often the schedule runs.
#[tokio::test]
async fn the_schedule_holds_the_address_a_secret_goes_to() {
    let (setup, with, without) = Setup::moved().await;
    let mut events = setup.engine.subscribe();
    setup.schedule().await;
    assert_eq!(setup.port(with).await, 4022);
    assert_eq!(setup.port(without).await, 2222);
    let held = setup.held().await;
    assert_eq!(held.len(), 1);
    assert_eq!(held[0].address.connection, with);
    assert_eq!((held[0].address.port, held[0].address.new_port), (4022, 22));
    assert_eq!(notices(&mut events), [1]);

    setup.schedule().await;
    assert_eq!(setup.held().await, held);
    assert!(notices(&mut events).is_empty(), "said once");
}

/// RC-130-78, RC-130-84: an agent's sync takes the rest of a host and keeps the address a stored
/// secret goes through; the person's own sync takes the address too.
#[tokio::test]
async fn an_agents_sync_keeps_the_address_a_secret_goes_through() {
    let setup = Setup::new(&two_hosts()).await;
    setup.refresh(false).await;
    let links = setup.db.inventory_links().await.expect("links");
    let gate = links[0].connection;
    let behind = ConnectionDraft {
        jump_id: Some(gate),
        ..ConnectionDraft::new("behind", "behind.example")
    };
    let behind = setup.db.create_connection(None, &behind).await;
    setup.store_secret(behind.expect("a connection").id).await;
    setup.move_away(gate).await;
    let patch = ConnectionPatch {
        name: Some("old-name".to_owned()),
        ..ConnectionPatch::default()
    };
    let renamed = setup.db.update_connection(gate, &patch).await;
    renamed.expect("another name");

    let report = setup.agents_sync().await;
    assert_eq!((report.updated, report.refused, report.held), (1, 0, 1));
    assert_eq!(report.refusals.len(), 1);
    assert_eq!(report.refusals[0].1, "endpoint_change_needs_gui");
    let stored = setup.db.connection(gate).await.expect("gate");
    assert_eq!((stored.name.as_str(), stored.port), ("web-01", 4022));

    // Its next preview changes nothing; the person's names the address and their sync takes it.
    let preview = setup.refresh(true).await;
    assert_eq!((preview.moved, preview.held), (1, 0));
    assert_eq!(preview.moves[0].name, "web-01");
    assert_eq!(
        (preview.moves[0].port, preview.moves[0].new_port),
        (4022, 22)
    );
    assert_eq!(setup.refresh(false).await.updated, 1);
    assert_eq!(setup.port(gate).await, 22);
    assert!(setup.held().await.is_empty());
}

/// Several at once: the permission of an agent ends for the connections that moved.
#[tokio::test]
async fn taking_over_moves_the_connections_and_ends_an_agents_permission() {
    let (setup, first, second) = Setup::moved().await;
    setup.store_secret(second).await;
    setup.schedule().await;
    let held = setup.held().await;
    assert_eq!(held.len(), 2);
    let grants = [first, second].map(|id| format!("connection_id={}", id.0));
    for grant in &grants {
        let target = Some(grant.clone());
        setup
            .engine
            .allow_mcp_for_session("s", "ssh_exec", target, None);
    }
    let allowed = || {
        grants.each_ref().map(|grant| {
            setup
                .engine
                .mcp_allowed_for_session("s", "ssh_exec", Some(grant))
        })
    };
    assert_eq!(allowed(), [true, true]);

    let one: Vec<HeldAddress> = held
        .iter()
        .filter(|held| held.address.connection == first)
        .cloned()
        .collect();
    assert_eq!(setup.take_over(seen(&one)).await, (vec![first], 0));
    assert_eq!(setup.port(first).await, 22);
    assert_eq!(setup.port(second).await, 4022);
    assert_eq!(allowed(), [false, true]);

    // The first one holds nothing any more; the second one is taken over all the same.
    assert_eq!(setup.take_over(seen(&held)).await, (vec![second], 1));
    assert_eq!(setup.port(second).await, 2222);
    assert_eq!(allowed(), [false, false]);
    assert!(setup.held().await.is_empty());
}

/// An address that is another one than the person saw is not taken over and stays held.
#[tokio::test]
async fn an_address_that_changed_since_is_not_taken_over() {
    let (setup, with, _) = Setup::moved().await;
    setup.schedule().await;
    let held = setup.held().await;
    let mut old = seen(&held);
    old[0].host = "older.example.net".to_owned();
    let mut events = setup.engine.subscribe();
    assert_eq!(setup.take_over(old).await, (Vec::new(), 1));
    assert!(
        matches!(events.try_recv(), Ok(EngineEvent::ConnectionTree { .. })),
        "the window reads the tree again"
    );
    assert_eq!(setup.port(with).await, 4022);
    assert_eq!(setup.held().await, held);
}

/// Taking over is the person's; an agent reads how many wait, not the addresses.
#[tokio::test]
async fn mcp_cannot_take_over() {
    let (setup, with, _) = Setup::moved().await;
    setup.schedule().await;
    let addresses = seen(&setup.held().await);
    let refused = setup
        .engine
        .dispatch_mcp(Command::TakeOverAddresses { addresses })
        .await
        .expect_err("gui only");
    assert!(matches!(refused, EngineError::GuiOnly { .. }), "{refused}");
    assert_eq!(setup.port(with).await, 4022);

    let listed = setup.engine.dispatch_mcp(Command::ListConnections).await;
    let Ok(Outcome::ConnectionTree { tree }) = listed else {
        panic!("the tree");
    };
    assert!(tree.held.is_empty());
    let listed = setup
        .engine
        .dispatch_mcp(Command::ListInventorySources {})
        .await;
    let Ok(Outcome::Inventory(outcome)) = listed else {
        panic!("an inventory outcome");
    };
    let InventoryOutcome::Sources { sources, .. } = *outcome else {
        panic!("the sources");
    };
    assert_eq!(sources[0].held, 1);
}
