//! What the operations queue takes from the settings: how it transfers, and how it copies a link.

use serde_json::Value;

use super::{
    COPY_LINKS_KEY, SettingSpec, TRANSFER_BUFFER_KEY, TRANSFER_COPY_ON_SERVER_KEY,
    TRANSFER_PER_CONNECTION_KEY, TRANSFER_RETRY_COUNT_KEY, TRANSFER_RETRY_DELAY_KEY,
    TRANSFER_SPEED_LIMIT_KEY, TRANSFER_TOTAL_KEY, setting, stored_setting,
};
use crate::Engine;

impl Engine {
    /// Hands the `transfers.*` settings to the operations queue (RC-060-05, the retries of
    /// RC-060-07). Read before each copy or move is submitted, so a change counts from the next
    /// one; without a database the queue keeps its defaults. The speed limit alone also counts as it
    /// is set ([`Engine::apply_speed_limit`]).
    pub(crate) async fn apply_transfer_settings(&self) {
        let Ok(db) = self.db() else {
            return;
        };
        let mut numbers = [0_usize; 5];
        for (number, key) in numbers.iter_mut().zip([
            TRANSFER_BUFFER_KEY,
            TRANSFER_PER_CONNECTION_KEY,
            TRANSFER_TOTAL_KEY,
            TRANSFER_RETRY_COUNT_KEY,
            TRANSFER_RETRY_DELAY_KEY,
        ]) {
            *number = stored_setting(db, key)
                .await
                .as_ref()
                .and_then(Value::as_u64)
                .and_then(|value| usize::try_from(value).ok())
                .unwrap_or(1);
        }
        self.apply_speed_limit().await;
        let on_server = stored_setting(db, TRANSFER_COPY_ON_SERVER_KEY).await;
        self.inner
            .ops
            .set_copy_on_server(on_server.as_ref().and_then(Value::as_bool).unwrap_or(true));
        let [buffer_kib, per_connection, total, attempts, delay_secs] = numbers;
        self.inner
            .ops
            .set_transfer_limits(buffer_kib.saturating_mul(1024), per_connection, total);
        self.inner.ops.set_retry(rc_ops::RetryPolicy {
            attempts: u32::try_from(attempts).unwrap_or(u32::MAX),
            delay: std::time::Duration::from_secs(u64::try_from(delay_secs).unwrap_or(1)),
        });
    }

    /// Hands the queue the stored speed limit, `transfers.speed_limit_kib`: the transfers that run
    /// take it at once (RC-130-83). Read and handed over under one lock, so a value read before a
    /// change never lands after it.
    pub(super) async fn apply_speed_limit(&self) {
        let _turn = self.inner.speed_limit_turn.lock().await;
        let Ok(db) = self.db() else {
            return;
        };
        if let Some(kib) = stored_setting(db, TRANSFER_SPEED_LIMIT_KEY).await {
            let kib = kib.as_u64().unwrap_or(0);
            self.inner.ops.set_speed_limit(kib.saturating_mul(1024));
        }
    }

    /// What a copy or a move does with a link to a folder (`ops.copy_links`, RC-080-63): stored,
    /// or the default when nothing valid is stored or no database is attached.
    pub async fn copy_links(&self) -> rc_ops::CopyLinks {
        let value = match self.db() {
            Ok(db) => stored_setting(db, COPY_LINKS_KEY).await,
            Err(_) => setting(COPY_LINKS_KEY).map(SettingSpec::default_value),
        };
        value
            .as_ref()
            .and_then(Value::as_str)
            .map_or_else(rc_ops::CopyLinks::default, rc_ops::CopyLinks::from_setting)
    }
}

#[cfg(test)]
#[path = "queue_tests.rs"]
mod tests;
