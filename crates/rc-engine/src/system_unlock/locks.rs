//! How often a vault of the database locked, in any process (RC-130-104): a lock ends the try of
//! every window that already runs. Every engine with a vault counts, `rcommander mcp` too.

use std::{
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use rc_db::Db;
use rc_vault::Vault;

use crate::Engine;

/// The waits after a lock that could not be counted; then it is given up.
const COUNT_AGAIN: [Duration; 4] = [
    Duration::from_millis(100),
    Duration::from_secs(1),
    Duration::from_secs(5),
    Duration::from_secs(30),
];

/// How long the end of a program waits for its last lock to be counted.
const COUNT_LIMIT: Duration = Duration::from_secs(2);

/// How often the end of the program looks whether the last lock is counted.
const LOOK_AGAIN: Duration = Duration::from_millis(20);

impl Engine {
    /// Counts each lock of `vault` from now on, on `runtime`.
    pub(crate) fn count_locks(&self, vault: &Vault, runtime: tokio::runtime::Handle) {
        let Ok(db) = self.db().cloned() else {
            return;
        };
        let uncounted = Arc::clone(&self.inner.system_unlock.uncounted);
        vault.on_lock(Arc::new(move || {
            uncounted.fetch_add(1, Ordering::AcqRel);
            runtime.spawn(count(db.clone(), Arc::clone(&uncounted)));
        }));
    }

    /// Waits a moment until each lock of the vault is counted: the program that locked it is about to
    /// end.
    pub async fn vault_locks_counted(&self) {
        let uncounted = &self.inner.system_unlock.uncounted;
        let counted = async {
            while uncounted.load(Ordering::Acquire) > 0 {
                tokio::time::sleep(LOOK_AGAIN).await;
            }
        };
        if tokio::time::timeout(COUNT_LIMIT, counted).await.is_err() {
            tracing::warn!("the vault's last lock was not counted before the end");
        }
    }
}

async fn count(db: Db, uncounted: Arc<AtomicUsize>) {
    for wait in COUNT_AGAIN {
        match db.count_vault_lock().await {
            Ok(()) => break,
            Err(error) => tracing::warn!(%error, "the vault's lock was not counted yet"),
        }
        tokio::time::sleep(wait).await;
    }
    uncounted.fetch_sub(1, Ordering::AcqRel);
}

/// Whether no vault of `db` locked since the count was `at_start`; one that cannot tell says no.
pub(super) async fn still_first(db: &Db, at_start: Option<i64>) -> bool {
    match db.vault_locks().await {
        Ok(locks) => at_start == Some(locks),
        Err(error) => {
            tracing::warn!(%error, "the vault's locks were not read; no opening through the system");
            false
        }
    }
}
