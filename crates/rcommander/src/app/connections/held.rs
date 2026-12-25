//! The new addresses an inventory names for connections with stored secrets, or for a jump host on
//! the way to one (RC-130-84): the automatic sync keeps the address, the manager shows the old and
//! the new one at the connection and at its source, and a click takes the new one over
//! (`inventory.take_over`) - exactly as it was shown; one that changed since is shown anew.

use rc_engine::{
    Command, ConnectionId, Outcome,
    inventory::{AddressMove, HeldAddress, InventoryOutcome, InventorySourceId, SeenAddress},
};

use super::{ConnectionManager, jobs::Then, run};
use crate::{
    app::Effect,
    i18n::{error_text, t},
};

impl ConnectionManager {
    /// The new address that waits for connection `id`.
    pub(super) fn held_address(&self, id: ConnectionId) -> Option<&HeldAddress> {
        let mut held = self.tree.tree.held.iter();
        held.find(|held| held.address.connection == id)
    }

    /// The new addresses that wait for the connections of `source`, by name.
    pub(super) fn held_of(&self, source: InventorySourceId) -> Vec<&HeldAddress> {
        let held = self.tree.tree.held.iter();
        held.filter(|held| held.source == source).collect()
    }

    /// Takes over the addresses `seen`. They leave the lists at once, so a second click asks
    /// nothing; the tree is read again after the answer and brings back what was refused.
    pub(super) fn take_over(&mut self, seen: Vec<SeenAddress>) -> Vec<Effect> {
        if seen.is_empty() {
            return Vec::new();
        }
        self.tree.tree.held.retain(|held| {
            !seen
                .iter()
                .any(|seen| seen.connection == held.address.connection)
        });
        let command = Command::TakeOverAddresses { addresses: seen };
        vec![run(Then::TakenOver, command)]
    }

    /// The answer: how many were taken over, or how many are other ones by now.
    pub(super) fn addresses_taken_over(
        &mut self,
        result: Result<Outcome, &'static str>,
    ) -> Vec<Effect> {
        match result {
            Ok(Outcome::Inventory(outcome)) => {
                if let InventoryOutcome::TakenOver { taken, changed } = *outcome {
                    self.note = Some(if changed > 0 {
                        (t!("inventory.held_changed", count = changed), true)
                    } else {
                        (t!("inventory.taken_over", count = taken.len()), false)
                    });
                }
            }
            Ok(_) => {}
            Err(code) => self.note = Some((error_text(code), true)),
        }
        vec![run(Then::Tree, Command::ListConnections)]
    }
}

/// `host:port`, an IPv6 address in brackets.
pub(super) fn shown_address(host: &str, port: u16) -> String {
    if host.contains(':') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    }
}

/// "web-01: old address -> new address".
pub(super) fn moved_text(address: &AddressMove) -> String {
    t!(
        "inventory.moved",
        name = address.name,
        from = shown_address(&address.host, address.port),
        to = shown_address(&address.new_host, address.new_port)
    )
}

#[cfg(test)]
#[path = "held_tests.rs"]
mod tests;
