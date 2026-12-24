//! What a start settles before a plugin runs (RC-130-30): the update installed last run takes over,
//! and an approval stored without the slots it was given for is completed by the version that ran
//! until then.

use std::collections::BTreeSet;

use rc_db::StoredPlugin;
use rc_plugin_host::{VersionChoice, VersionRole, default_version};

use crate::{Engine, EngineError, plugin_connections::signed_slots};

/// The version that is fixed as the active one once `row`'s pending version takes over, `loaded`
/// being those of its versions that verify. `None` lets the newest run, which the pending one is as
/// a rule and which leaves later updates their way. A pending one that is not is fixed, or a
/// version the person went back from would run in its place; one that does not verify changes
/// nothing.
fn active_after(row: &StoredPlugin, loaded: &[&str]) -> Option<String> {
    let pending = row.pending_version.as_deref()?;
    if !loaded.contains(&pending) {
        return row.active_version.clone();
    }
    let free = VersionChoice {
        active: None,
        staged: row.staged_version.clone(),
    };
    (default_version(loaded, Some(&free)) != Some(pending)).then(|| pending.to_owned())
}

impl Engine {
    /// The updates installed beside a running version take over.
    pub(super) async fn take_over_updates(&self) -> Result<(), EngineError> {
        let db = self.db()?;
        let mut rows = db.plugins().await?;
        rows.retain(|row| row.pending_version.is_some());
        if rows.is_empty() {
            return Ok(());
        }
        let entries = self.plugin_inventory(&self.plugin_state().await?).await?;
        for row in rows {
            let loaded: Vec<&str> = entries
                .iter()
                .filter(|entry| entry.id == row.id && entry.manifest.is_some())
                .map(|entry| entry.version.as_str())
                .collect();
            let active = active_after(&row, &loaded);
            let staged = row.staged_version.as_deref();
            db.set_plugin_versions(&row.id, active.as_deref(), staged, None)
                .await?;
        }
        Ok(())
    }

    /// Completes the approvals of plugin connections stored before 0.49, which do not say which
    /// slots were kept for the signature: those of the version that ran until now. One whose
    /// plugin does not verify is taken back: a version installed later never stands in for it.
    pub(super) async fn complete_approvals(&self) -> Result<(), EngineError> {
        let db = self.db()?;
        let open: BTreeSet<String> = db
            .plugin_connections()
            .await?
            .into_iter()
            .filter(|connection| connection.approved && connection.signed_slots.is_none())
            .map(|connection| connection.plugin_id)
            .collect();
        if open.is_empty() {
            return Ok(());
        }
        let entries = self.plugin_inventory(&self.plugin_state().await?).await?;
        for entry in entries {
            let ran = entry.role == Some(VersionRole::Default) && open.contains(&entry.id);
            if let Some(manifest) = entry.manifest.filter(|_| ran) {
                let slots = signed_slots(&manifest);
                db.adopt_signed_slots(&manifest.id, &manifest.public_key, &slots)
                    .await?;
            }
        }
        db.withdraw_open_approvals().await?;
        Ok(())
    }
}

#[cfg(test)]
#[path = "takeover_tests.rs"]
mod tests;
