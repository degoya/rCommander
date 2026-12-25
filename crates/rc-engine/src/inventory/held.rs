//! The addresses a sync held back (RC-130-84, `rc_db::inventory`'s `held.rs`): said once to the
//! window, and taken over by the person.

use rc_db::inventory::SeenAddress;

use super::{InventoryOutcome, commands::answer};
use crate::{Engine, EngineError, EngineEvent, Outcome, TreeChange, TreeItem};

impl Engine {
    /// `inventory.take_over`: the person's yes to the addresses they saw. One that is another by
    /// now stays held and is only counted; the window reads the tree again and shows it anew.
    pub(crate) async fn take_over_addresses(
        &self,
        seen: &[SeenAddress],
    ) -> Result<Outcome, EngineError> {
        let db = self.db()?;
        let routes = self.open_routes().await;
        let taken = db.take_over_addresses(seen).await?;
        // Another server, as after a change in the window: what is open lets go of the old one
        // and an agent's permission ends.
        self.connections_changed(&taken, routes).await;
        // One event for all of them; it reads the whole tree again. With none taken over the
        // window's list is out of date all the same.
        if let Some(seen) = seen.first() {
            self.publish(EngineEvent::ConnectionTree {
                item: TreeItem::Connection(*taken.first().unwrap_or(&seen.connection)),
                change: TreeChange::Updated,
            });
        }
        Ok(answer(InventoryOutcome::TakenOver {
            changed: seen.len().saturating_sub(taken.len()),
            taken,
        }))
    }

    /// Tells the window how many new addresses wait for the person.
    pub(super) async fn announce_held_addresses(&self) {
        let held = match self.db() {
            Ok(db) => db.held_addresses().await.map_or(0, |held| held.len()),
            Err(_) => 0,
        };
        if held > 0 {
            self.publish(EngineEvent::AddressesHeld { count: held });
        }
    }
}
