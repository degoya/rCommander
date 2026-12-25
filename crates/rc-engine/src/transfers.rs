//! Transfers that survive a lost connection and a restart (RC-060-07): the engine's side of the
//! operations queue's hooks.
//!
//! The [`TransferStore`] is the table `transfer_jobs` of the database: a copy or move to or from
//! a saved connection, or from disk to disk (RC-080-04), is kept from its submission until it is
//! over (a quick connection's id means nothing after a restart, so its jobs are not kept). The [`Reconnect`] hook opens a server's backend again
//! ([`Engine::open_vfs`]) without announcing a locked vault: a job has no window to ask in.
//! [`Engine::restore_transfers`] puts the jobs the last run left back into the queue, paused. A
//! job of a batch - one of the jobs per source of one operation, RC-010-14 - is stored with its
//! batch (`"batch"` beside the spec's fields), and the jobs of one batch come back as siblings.
//! `"servers"` are the ones it began on: it is not resumed on others (RC-130-23).
//! `"owner"` is the process that runs it (RC-120-90): a second window leaves the jobs of a
//! running one alone and takes those of an ended one over, each by one window only.
//!
//! A stored row is input like any other. One that does not read as a transfer on this machine or
//! to or from a saved connection, with plain absolute paths, is logged by its id and dropped -
//! never run. A store
//! that fails is logged too; it costs the resume after a restart, never the job.

use std::{
    io,
    path::{Component, Path},
    sync::{Arc, Weak},
};

use async_trait::async_trait;
use rc_db::StoredTransfer;
use rc_ops::{
    BatchId, FileMark, JobKind, JobServers, JobSnapshot, JobSpec, NewFiles, OpsError, Reconnect,
    SavedJob, TransferStore, is_kept,
};
use rc_vfs::{BackendId, Vfs, VfsError, VfsPath};
use serde::Deserialize;
use serde_json::{Map, Value};

use crate::{Engine, EngineError, EngineEvent, Inner};

/// The hooks hold the engine weakly: the queue they live in is the engine's own.
struct Hooks(Weak<Inner>);

impl Hooks {
    fn engine(&self) -> Option<Engine> {
        self.0.upgrade().map(|inner| Engine { inner })
    }
}

impl Engine {
    /// Gives the operations queue its store and its reconnect hook - the hook that lets go of
    /// an archive before an update replaces it (`archives.rs`), and the virus check's (`scans.rs`).
    pub(crate) fn install_transfer_hooks(&self) {
        let hooks = Arc::new(Hooks(Arc::downgrade(&self.inner)));
        self.inner
            .ops
            .set_store(Arc::clone(&hooks) as Arc<dyn TransferStore>);
        self.inner.ops.set_reconnect(hooks as Arc<dyn Reconnect>);
        let scans = Arc::new(crate::scans::ScanHooks(Arc::downgrade(&self.inner)));
        self.inner
            .ops
            .set_scans(Arc::clone(&scans) as Arc<dyn rc_ops::Scans>);
        self.inner.ops.set_new_files(scans as Arc<dyn NewFiles>);
        self.install_archive_release();
    }

    /// Puts the transfer jobs the last run left in the middle back into the queue, paused and
    /// resumable: `ops.resume` continues one, `ops.cancel` discards it. The jobs of another window
    /// that still runs stay its own. The window calls it once at the start, after the database is
    /// attached and before it runs a job of its own; a headless `rcommander mcp` does not.
    ///
    /// # Errors
    ///
    /// No database is attached, or it cannot be read.
    pub async fn restore_transfers(&self) -> Result<Vec<JobSnapshot>, EngineError> {
        let mut rows = Vec::new();
        for row in self.db()?.transfers().await? {
            if self.take_over(&row).await? {
                rows.push(row);
            }
        }
        // Also without a row: the queue window shows the speed limit from the start (RC-130-83).
        self.apply_transfer_settings().await;
        if rows.is_empty() {
            return Ok(Vec::new());
        }
        // The rows of one batch together, in the order of their first row.
        let mut groups: Vec<(Option<BatchId>, Vec<SavedJob>)> = Vec::new();
        let mut dropped = Vec::new();
        for row in rows {
            let Some((saved, batch)) = read_row(&row) else {
                dropped.push(row.id);
                continue;
            };
            match groups
                .iter_mut()
                .find(|(kept, _)| batch.is_some() && *kept == batch)
            {
                Some((_, jobs)) => jobs.push(saved),
                None => groups.push((batch, vec![saved])),
            }
        }
        let mut restored = Vec::new();
        for (_, jobs) in groups {
            let records: Vec<i64> = jobs.iter().map(|saved| saved.record).collect();
            for (record, job) in records.into_iter().zip(self.inner.ops.restore_batch(jobs)) {
                match job {
                    Ok(job) => restored.push(job),
                    Err(_) => dropped.push(record),
                }
            }
        }
        for id in dropped {
            tracing::warn!(record = id, "a kept transfer job does not read; dropped");
            if let Err(error) = self.db()?.forget_transfer(id).await {
                tracing::warn!(record = id, %error, "a kept transfer job stays");
            }
        }
        if !restored.is_empty() {
            self.publish(EngineEvent::QueueChanged);
        }
        Ok(restored)
    }

    /// Whether the job of `row` is this process's to put back: its own process has ended, or it
    /// names none, and no other start took it first. A row that is no JSON object is taken as it
    /// is, to be dropped.
    async fn take_over(&self, row: &StoredTransfer) -> Result<bool, EngineError> {
        let own = std::process::id();
        let Ok(mut fields) = serde_json::from_str::<Map<String, Value>>(&row.spec) else {
            return Ok(true);
        };
        let owner = fields.get(OWNER).and_then(Value::as_u64);
        // This process's own number on a job it did not start: an ended one had it before.
        let runs = owner
            .and_then(|pid| u32::try_from(pid).ok())
            .is_some_and(|pid| pid != own && crate::unpacked::alive(pid));
        if runs {
            return Ok(false);
        }
        fields.insert(OWNER.to_owned(), own.into());
        let claimed = Value::Object(fields).to_string();
        Ok(self
            .db()?
            .claim_transfer(row.id, &row.spec, &claimed)
            .await?)
    }
}

/// The field of a stored row that names the process its job runs in.
const OWNER: &str = "owner";

/// What a stored row holds beside the spec and its owner: the batch of the job, when it is one of
/// several, and the servers it began on (RC-130-23).
#[derive(Deserialize)]
struct Kept {
    #[serde(default)]
    batch: Option<BatchId>,
    /// The servers it began on; none in a row from before 0.48.
    #[serde(default)]
    servers: JobServers,
}

/// The job of a stored row and its batch, when it is a transfer on this machine or to or from
/// saved connections, with plain absolute paths.
fn read_row(row: &StoredTransfer) -> Option<(SavedJob, Option<BatchId>)> {
    let spec: JobSpec = serde_json::from_str(&row.spec).ok()?;
    let Kept { batch, servers } = serde_json::from_str(&row.spec).ok()?;
    if !is_kept(&spec.kind) || !locations(&spec.kind).iter().all(|path| plain(path)) {
        return None;
    }
    let mark = match &row.file {
        Some(file) => {
            let mark: FileMark = serde_json::from_str(file).ok()?;
            if !is_plain(&mark.source) || !is_plain(&mark.target) {
                return None;
            }
            Some(mark)
        }
        None => None,
    };
    let saved = SavedJob {
        record: row.id,
        spec,
        mark,
        servers,
    };
    Some((saved, batch))
}

/// Every location a transfer names.
pub(crate) fn locations(kind: &JobKind) -> Vec<&VfsPath> {
    match kind {
        JobKind::Copy { sources, target } | JobKind::Move { sources, target } => {
            sources.iter().chain([target]).collect()
        }
        JobKind::CopyAs { source, target } | JobKind::MoveAs { source, target } => {
            vec![source, target]
        }
        _ => Vec::new(),
    }
}

/// A location a kept job may name: on this machine or a saved connection, never an archive or
/// a quick connection, with a plain absolute path.
pub(crate) fn plain(location: &VfsPath) -> bool {
    let backend = match location.backend {
        BackendId::Local => true,
        BackendId::Sftp { connection_id, .. } | BackendId::Ftp { connection_id } => {
            connection_id > 0
        }
        _ => false,
    };
    backend && is_plain(&location.path)
}

/// An absolute path without `..`.
fn is_plain(path: &Path) -> bool {
    let absolute = path.is_absolute() || path.starts_with("/");
    absolute
        && !path
            .components()
            .any(|component| component == Component::ParentDir)
}

#[async_trait]
impl TransferStore for Hooks {
    async fn save(&self, spec: &JobSpec) -> Option<i64> {
        self.save_in(spec, None, &JobServers::default()).await
    }

    async fn save_in(
        &self,
        spec: &JobSpec,
        batch: Option<BatchId>,
        servers: &JobServers,
    ) -> Option<i64> {
        if !locations(&spec.kind).iter().all(|path| plain(path)) {
            return None;
        }
        let engine = self.engine()?;
        let db = engine.db().ok()?;
        let mut value = serde_json::to_value(spec).ok()?;
        if let Some(fields) = value.as_object_mut() {
            fields.insert(OWNER.to_owned(), std::process::id().into());
            if let Some(batch) = batch {
                fields.insert("batch".to_owned(), batch.into());
            }
            if *servers != JobServers::default() {
                fields.insert("servers".to_owned(), serde_json::to_value(servers).ok()?);
            }
        }
        let json = serde_json::to_string(&value).ok()?;
        match db.save_transfer(&json).await {
            Ok(id) => Some(id),
            Err(error) => {
                tracing::warn!(%error, "a transfer job is not kept for a resume after a restart");
                None
            }
        }
    }

    async fn mark(&self, record: i64, mark: &FileMark) {
        let Some(engine) = self.engine() else {
            return;
        };
        let (Ok(db), Ok(json)) = (engine.db(), serde_json::to_string(mark)) else {
            return;
        };
        if let Err(error) = db.mark_transfer(record, &json).await {
            tracing::warn!(record, %error, "the file of a kept transfer job is not recorded");
        }
    }

    async fn forget(&self, record: i64) {
        let Some(engine) = self.engine() else {
            return;
        };
        let Ok(db) = engine.db() else {
            return;
        };
        if let Err(error) = db.forget_transfer(record).await {
            tracing::warn!(record, %error, "a finished transfer job stays kept until the sweep");
        }
    }
}

#[async_trait]
impl Reconnect for Hooks {
    async fn reconnect(&self, backend: &BackendId) -> Result<Arc<dyn Vfs>, OpsError> {
        let engine = self.engine().ok_or(OpsError::BackendUnavailable)?;
        let location = VfsPath {
            backend: backend.clone(),
            path: "/".into(),
        };
        engine
            .open_vfs(&location, false)
            .await
            .map_err(|error| match error {
                EngineError::Ops(error) => error,
                EngineError::Vfs(error) => OpsError::from(error),
                // The reason by its code only: a session's error may quote the server. A proxy
                // that refuses is not waited for (RC-130-76).
                other => OpsError::from(VfsError::Io {
                    path: location.path.clone(),
                    source: io::Error::new(
                        if crate::commands::way_refuses(&other) {
                            io::ErrorKind::PermissionDenied
                        } else {
                            io::ErrorKind::NotConnected
                        },
                        other.code(),
                    ),
                }),
            })
    }

    fn server(&self, backend: &BackendId) -> Option<String> {
        self.engine()?.inner.ops.server_of(backend)
    }

    async fn host_url(&self, backend: &BackendId) -> Option<String> {
        self.engine()?.server_url(backend).await
    }
}

#[cfg(test)]
#[path = "transfers_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "transfers_crash_tests.rs"]
mod crash_tests;
