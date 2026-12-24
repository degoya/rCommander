//! The lease book (RC-100-38, RC-130-11): secrets a vault lends, and who uses each.
//!
//! A source whose manifest says `[secrets] checkout = true` is asked `checkout` instead of `get`
//! (`checkout.rs`). Each lease is held here, in memory only, with everybody who uses it. A login
//! takes a [`LeaseClaim`] before it asks for the first secret and hands it to the session it
//! becomes; one claim covers a whole chain of jump hosts. Another login of the same connection
//! while a lease stands joins it, so the system lends once and nobody gives back what another
//! still uses: a lease goes back (`returns.rs`) with the last claim on it. A claim ends when its
//! session does - closed, lost or idle -, when its login fails or is given up, and by itself when
//! it is dropped. A test's claim stands alone: it borrows for itself, and what a session holds, a
//! one-time password perhaps, is not used a second time.
//!
//! A lease the system ends by itself (`expires`, less [`EXPIRY_MARGIN_SECS`]) serves no further
//! login: the next one checks out anew. So does one lent for a server (contract 0.9.0) or an entry
//! the connection no longer names. The sessions that use it keep it until they end. A source at an
//! entered address is kept with its lease, its access with it: the lease goes back even when the
//! vault locked itself meanwhile.

use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex, Weak},
    time::{SystemTime, UNIX_EPOCH},
};

use rc_plugin_api::secrets::LeaseTarget;
use rc_plugin_host::Lease;
use rc_vault::SecretString;
use tokio::{runtime::Handle, sync::OwnedMutexGuard};

use super::{LentSecret, LoadedSource, SecretSourceRef, returns::Returns};
use crate::recover::LockOrRecover as _;
use crate::{ConnectionId, Engine, Inner, SecretRef};

/// A lease that ends within this many seconds counts as ended: a login started with it might not
/// finish in time.
pub(crate) const EXPIRY_MARGIN_SECS: u64 = 30;

/// The leases held, the reasons given and what is still to be given back.
#[derive(Default)]
pub(crate) struct Leases {
    book: Mutex<Book>,
    reasons: Mutex<HashMap<ConnectionId, String>>,
    /// One checkout per connection at a time: the second login finds what the first was lent.
    pub(super) checkouts: Turns,
    /// One FTP login per connection at a time, for the same reason: it takes the first one's
    /// session, as an SSH login does by its slot in the pool.
    pub(crate) ftp_logins: Turns,
    pub(super) returns: Returns,
}

#[derive(Default)]
struct Book {
    next: u64,
    /// The claims that have not ended.
    open: HashSet<u64>,
    held: Vec<Held>,
}

/// A place in a line per connection.
#[derive(Default)]
pub(crate) struct Turns(Mutex<HashMap<ConnectionId, Arc<tokio::sync::Mutex<()>>>>);

impl Turns {
    /// Waits for the turn of connection `id`; it lasts as long as the guard.
    pub(crate) async fn take(&self, id: ConnectionId) -> OwnedMutexGuard<()> {
        let turn = {
            let mut turns = self.0.lock_or_recover("leases.turns");
            turns.retain(|other, turn| *other == id || Arc::strong_count(turn) > 1);
            Arc::clone(turns.entry(id).or_default())
        };
        turn.lock_owned().await
    }
}

/// Who a lease is lent to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Claimant {
    id: u64,
    /// Shares no lease with another: a test's.
    alone: bool,
}

/// What a login was lent, as its session remembers it.
#[derive(Clone)]
struct Taken {
    secret: SecretRef,
    lent: LentAs,
}

/// By whom a secret was lent, and with which account.
#[derive(Clone)]
pub(crate) struct LentAs {
    pub(crate) source: String,
    pub(crate) user: Option<String>,
}

/// One login's, then its session's, use of the lease book. Ended by [`Engine::end_claim`], which
/// waits for the leases to go back; dropped without it - a login given up, a task aborted - it
/// gives them back beside everything else.
pub(crate) struct LeaseClaim {
    claimant: Claimant,
    taken: Mutex<Vec<Taken>>,
    engine: Weak<Inner>,
    runtime: Option<Handle>,
}

impl LeaseClaim {
    pub(super) fn claimant(&self) -> Claimant {
        self.claimant
    }

    /// Notes what was lent for `secret`, in the place of what was before.
    pub(super) fn note(&self, secret: SecretRef, lent: LentAs) {
        let mut taken = self.taken.lock_or_recover("leases.taken");
        match taken.iter_mut().find(|taken| taken.secret == secret) {
            Some(before) => before.lent = lent,
            None => taken.push(Taken { secret, lent }),
        }
    }

    /// What this login was lent for `secret`, whether it still stands or not.
    pub(super) fn lent(&self, secret: SecretRef) -> Option<LentAs> {
        let taken = self.taken.lock_or_recover("leases.taken");
        let found = taken.iter().find(|taken| taken.secret == secret);
        found.map(|taken| taken.lent.clone())
    }

    /// The account this login was lent for `connection` first: the one it logged in as.
    pub(super) fn account(&self, connection: ConnectionId) -> Option<String> {
        let taken = self.taken.lock_or_recover("leases.taken");
        taken
            .iter()
            .filter(|taken| taken.secret.connection == connection)
            .find_map(|taken| taken.lent.user.clone())
    }
}

impl Drop for LeaseClaim {
    fn drop(&mut self) {
        let Some(inner) = self.engine.upgrade() else {
            return;
        };
        let engine = Engine { inner };
        for returned in engine.inner.remotes.leases.end(self.claimant) {
            match &self.runtime {
                Some(runtime) => drop(engine.start_return(runtime, returned)),
                None => tracing::warn!("a lent secret could not be given back"),
            }
        }
    }
}

/// One lease held for a connection's secret.
struct Held {
    secret: SecretRef,
    source: String,
    name: String,
    entry_id: String,
    lease_id: String,
    value: SecretString,
    /// The account the system lent with it.
    user: Option<String>,
    expires: Option<u64>,
    /// The server it was lent for; `None` when the source was not told.
    target: Option<LeaseTarget>,
    lender: Option<Arc<LoadedSource>>,
    /// The claims that use it; never empty.
    users: Vec<u64>,
    /// Whether another login may join: not a test's, and not one that no longer serves.
    open: bool,
}

impl Held {
    /// Whether the lease still stands for `reference` on `target` at `now`: the same source and
    /// entry, the server it was lent for, and not about to end.
    fn serves(&self, reference: &SecretSourceRef, target: &LeaseTarget, now: u64) -> bool {
        self.source == reference.source
            && self.entry_id == reference.entry_id
            && self.target.as_ref().is_none_or(|lent| {
                (&lent.host, lent.port, &lent.user) == (&target.host, target.port, &target.user)
            })
            && self.stands(now)
    }

    /// Whether it does not end within [`EXPIRY_MARGIN_SECS`] of `now`.
    fn stands(&self, now: u64) -> bool {
        self.expires
            .is_none_or(|end| now.saturating_add(EXPIRY_MARGIN_SECS) < end)
    }

    fn lent(&self) -> LentSecret {
        LentSecret {
            value: self.value.clone(),
            user: self.user.clone(),
        }
    }

    fn returned(self) -> Returned {
        Returned {
            source: self.source,
            name: self.name,
            lease_id: self.lease_id,
            expires: self.expires,
            lender: self.lender,
            failed_before: false,
        }
    }
}

/// A lease taken out of the book, to be given back to its source.
pub(crate) struct Returned {
    pub(super) source: String,
    /// The source as the person knows it.
    pub(super) name: String,
    pub(super) lease_id: String,
    pub(super) expires: Option<u64>,
    /// The source as it lent, for one whose access lies in the vault.
    pub(super) lender: Option<Arc<LoadedSource>>,
    /// Whether its source refused it already: the person was told then.
    pub(super) failed_before: bool,
}

/// A lease about to be held: what it was lent for, and by whom.
pub(crate) struct Lending {
    pub(crate) lease: Lease,
    /// The source as the person knows it.
    pub(crate) name: String,
    pub(crate) target: Option<LeaseTarget>,
    pub(crate) lender: Option<Arc<LoadedSource>>,
}

/// What the book holds for one secret.
pub(crate) enum Found {
    /// A lease that still stands, used by the asking login too from now on.
    Value(LentSecret, LentAs),
    /// Leases that no longer stand and nobody else uses, taken out to be given back.
    Stale(Vec<Returned>),
    Nothing,
}

impl Leases {
    fn book(&self) -> std::sync::MutexGuard<'_, Book> {
        self.book.lock_or_recover("leases.book")
    }

    fn begin(&self, alone: bool) -> Claimant {
        let mut book = self.book();
        let id = book.next;
        book.next += 1;
        book.open.insert(id);
        Claimant { id, alone }
    }

    /// The held lease of `reference`'s connection and kind for `target` at `now`: `claimant`'s
    /// own, or another login's that it joins.
    pub(crate) fn find(
        &self,
        reference: &SecretSourceRef,
        target: &LeaseTarget,
        now: u64,
        claimant: Claimant,
    ) -> Found {
        let mut book = self.book();
        let secret = secret_of(reference);
        for held in &mut book.held {
            let own = held.users.contains(&claimant.id);
            if held.secret != secret || !(own || held.open && !claimant.alone) {
                continue;
            }
            if held.serves(reference, target, now) {
                if !own {
                    held.users.push(claimant.id);
                }
                let by = LentAs {
                    source: held.name.clone(),
                    user: held.user.clone(),
                };
                return Found::Value(held.lent(), by);
            }
            // No further login takes it; whoever uses it keeps it until they end.
            held.open = false;
            held.users.retain(|user| *user != claimant.id);
        }
        let stale = book.unused();
        if stale.is_empty() {
            Found::Nothing
        } else {
            Found::Stale(stale)
        }
    }

    /// Holds `lending` for `reference` and `claimant`; answers it when the claim has ended
    /// meanwhile and nobody is left to use it.
    pub(super) fn hold(
        &self,
        reference: &SecretSourceRef,
        lending: Lending,
        claimant: Claimant,
    ) -> Option<Returned> {
        let Lending {
            lease,
            name,
            target,
            lender,
        } = lending;
        let held = Held {
            secret: secret_of(reference),
            source: reference.source.clone(),
            name,
            entry_id: reference.entry_id.clone(),
            lease_id: lease.id,
            value: lease.value,
            user: lease.user,
            expires: lease.expires,
            target,
            lender,
            users: vec![claimant.id],
            open: !claimant.alone,
        };
        let mut book = self.book();
        if !book.open.contains(&claimant.id) {
            return Some(held.returned());
        }
        book.held.push(held);
        None
    }

    /// The lease `claimant` uses for `secret`, whatever the connection names now, while it
    /// stands at `now`.
    pub(super) fn own(
        &self,
        secret: SecretRef,
        now: u64,
        claimant: Claimant,
    ) -> Option<SecretString> {
        let book = self.book();
        let mut held = book.held.iter();
        held.find(|held| {
            held.secret == secret && held.users.contains(&claimant.id) && held.stands(now)
        })
        .map(|held| held.value.clone())
    }

    /// Ends `claimant`: the leases nobody else uses, to be given back.
    fn end(&self, claimant: Claimant) -> Vec<Returned> {
        let mut book = self.book();
        book.open.remove(&claimant.id);
        for held in &mut book.held {
            held.users.retain(|user| *user != claimant.id);
        }
        book.unused()
    }

    /// Takes `claimant` off its lease for `secret` alone; that lease, when nobody else uses it.
    pub(super) fn leave(&self, secret: SecretRef, claimant: Claimant) -> Vec<Returned> {
        let mut book = self.book();
        for held in &mut book.held {
            if held.secret == secret {
                held.users.retain(|user| *user != claimant.id);
            }
        }
        book.unused()
    }

    /// Takes out every lease `source` lent, whoever uses it.
    pub(super) fn take_from(&self, source: &str) -> Vec<Returned> {
        let mut book = self.book();
        for held in &mut book.held {
            if held.source == source {
                held.users.clear();
            }
        }
        book.unused()
    }

    /// Takes out every lease, whoever uses it; the claims go on.
    pub(super) fn take_held(&self) -> Vec<Returned> {
        let mut book = self.book();
        book.held.drain(..).map(Held::returned).collect()
    }

    /// Takes out every lease and ends every claim: what a checkout under way is still lent goes
    /// back at once.
    pub(super) fn take_all(&self) -> Vec<Returned> {
        let mut book = self.book();
        book.open.clear();
        book.held.drain(..).map(Held::returned).collect()
    }

    /// How many leases `connection` holds.
    #[cfg(test)]
    pub(crate) fn held_by(&self, connection: ConnectionId) -> usize {
        let book = self.book();
        let of = |held: &&Held| held.secret.connection == connection;
        book.held.iter().filter(of).count()
    }

    pub(super) fn reason(&self, connection: ConnectionId) -> Option<String> {
        self.reasons
            .lock_or_recover("leases.reasons")
            .get(&connection)
            .cloned()
    }

    pub(super) fn set_reason(&self, connection: ConnectionId, reason: Option<String>) {
        let mut reasons = self.reasons.lock_or_recover("leases.reasons");
        match reason {
            Some(reason) => reasons.insert(connection, reason),
            None => reasons.remove(&connection),
        };
    }
}

impl Book {
    /// Takes out the leases nobody uses.
    fn unused(&mut self) -> Vec<Returned> {
        self.held
            .extract_if(.., |held| held.users.is_empty())
            .map(Held::returned)
            .collect()
    }
}

/// The secret `reference` stands for.
fn secret_of(reference: &SecretSourceRef) -> SecretRef {
    SecretRef {
        connection: reference.connection_id,
        kind: reference.kind,
    }
}

/// Seconds since the Unix epoch; 0 for a clock before it.
pub(crate) fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

impl Engine {
    /// The claim of a login that is about to start.
    pub(crate) fn lease_claim(&self) -> Arc<LeaseClaim> {
        self.claim(false)
    }

    /// The claim of a test login, which shares no lease with a session.
    pub(crate) fn lone_claim(&self) -> Arc<LeaseClaim> {
        self.claim(true)
    }

    fn claim(&self, alone: bool) -> Arc<LeaseClaim> {
        Arc::new(LeaseClaim {
            claimant: self.inner.remotes.leases.begin(alone),
            taken: Mutex::default(),
            engine: Arc::downgrade(&self.inner),
            runtime: Handle::try_current().ok(),
        })
    }

    /// Ends `claim` and waits until what nobody else uses went back. Again does nothing.
    pub(crate) async fn end_claim(&self, claim: &LeaseClaim) {
        let returned = self.inner.remotes.leases.end(claim.claimant);
        self.give_back(returned).await;
    }
}

#[cfg(test)]
#[path = "leases_tests.rs"]
mod tests;
