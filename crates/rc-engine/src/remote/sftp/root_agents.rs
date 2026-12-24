//! What an MCP call may do with files as root (RC-120-78, the owner's decision of 2026-12-16).
//!
//! Reading them is asked once per connection; the person's yes holds until rCommander closes, the
//! connection changes or its files as root are switched off. Writing is asked every time, as a
//! destructive call.
//!
//! Decided where a call reaches the backend, not by what the panels show: a tab behind another one,
//! an archive on the server, a comparison's other side and a program's calls all come through
//! [`Engine::root_for_call`]. The MCP server's gate runs each call under [`with_mcp_root_watch`],
//! asks the person about what it was refused for and runs it again. A call without that watch is
//! refused just the same.

use std::{
    cell::RefCell,
    future::Future,
    sync::Arc,
    time::{Duration, Instant},
};

use rc_ops::{JobId, JobSnapshot, JobSpec, QueueListId, StepJournal};
use rc_vfs::BackendId;
use serde_json::Value;

use crate::{
    Command, ConnectionId, Engine, EngineError, McpAsk, McpJudged, McpVerdict, Outcome, PanelId,
    SessionError, mcp_questions::judged_without_root, read_guard,
};

/// The tool name the person's yes to reading is kept under, beside the grants of the tools: the
/// window's status bar counts it and takes it back with them.
const READ_GRANT: &str = "root_files";

/// What a call needs a person's yes for.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct McpRootWants {
    /// The server whose files as root the call was refused, and whether it writes: writing is
    /// asked each time, reading once per connection.
    pub refused: Option<(ConnectionId, bool)>,
    /// The servers whose files as root the call's answer names though nobody let agents read them.
    pub named: Vec<ConnectionId>,
}

tokio::task_local! {
    static WANTS: RefCell<McpRootWants>;
}

/// Runs `future`, one MCP tool call, and says what it needs a person's yes for.
pub async fn with_mcp_root_watch<F: Future>(future: F) -> (F::Output, McpRootWants) {
    WANTS
        .scope(RefCell::default(), async move {
            let output = future.await;
            (output, WANTS.with(RefCell::take))
        })
        .await
}

/// The connection whose files as root `backend` shows, also from inside an archive on them.
fn root_connection(backend: &BackendId) -> Option<ConnectionId> {
    match backend {
        BackendId::Sftp {
            connection_id,
            root: true,
        } => Some(ConnectionId(*connection_id)),
        BackendId::Archive { outer, .. } => root_connection(&outer.backend),
        _ => None,
    }
}

/// Every connection whose files as root `value`, a serialized answer or job, names.
fn named_in(value: &Value, found: &mut Vec<ConnectionId>) {
    match value {
        Value::Object(map) => {
            if map.get("root") == Some(&Value::Bool(true))
                && let Some(id) = map.get("connection_id").and_then(Value::as_i64)
                && !found.contains(&ConnectionId(id))
            {
                found.push(ConnectionId(id));
            }
            map.values().for_each(|value| named_in(value, found));
        }
        Value::Array(items) => items.iter().for_each(|value| named_in(value, found)),
        _ => {}
    }
}

fn target(id: ConnectionId) -> String {
    format!("connection_id={}", id.0)
}

impl Engine {
    /// Whether the running MCP call may reach `backend`; always for a person and for any files but
    /// root's.
    ///
    /// # Errors
    ///
    /// `root_files_ask`: a person must be asked first.
    pub(crate) fn root_for_call(&self, backend: &BackendId) -> Result<(), EngineError> {
        match root_connection(backend).filter(|_| read_guard::from_mcp()) {
            Some(id) => self.root_call_allowed(id),
            None => Ok(()),
        }
    }

    fn root_call_allowed(&self, id: ConnectionId) -> Result<(), EngineError> {
        let write = judged_without_root();
        if !write && self.root_read_allowed(id) {
            return Ok(());
        }
        let _ = WANTS.try_with(|wants| wants.borrow_mut().refused = Some((id, write)));
        Err(EngineError::Session(SessionError::RootFilesAsk))
    }

    /// Whether a person let agents read the files of `id` as root.
    #[must_use]
    pub fn root_read_allowed(&self, id: ConnectionId) -> bool {
        self.mcp_allowed_for_session("", READ_GRANT, Some(&target(id)))
    }

    /// Asks the person whether agents may read the files of `id` as root, `ask` the call that wants
    /// to. One question at a time: calls that waited for it share its answer.
    pub async fn ask_root_read(
        &self,
        id: ConnectionId,
        ask: McpAsk,
        within: Duration,
    ) -> McpVerdict {
        let came = Instant::now();
        let mut answered = self.inner.remotes.root.asked.lock().await;
        if self.root_read_allowed(id) {
            return McpVerdict::Allowed;
        }
        if answered.get(&id).is_some_and(|at| *at > came) {
            return McpVerdict::Denied;
        }
        let verdict = self.ask_mcp(ask, within).await;
        if verdict == McpVerdict::Allowed {
            self.allow_mcp_for_session("", READ_GRANT, Some(target(id)), None);
        } else {
            answered.insert(id, Instant::now());
        }
        verdict
    }

    /// Whether any tab of a panel, shown or behind another one, or an open backend shows files as
    /// root: only then can an MCP call reach them, as none opens them itself.
    #[must_use]
    pub fn root_in_reach(&self) -> bool {
        let open = self.inner.remotes.sftp().keys().any(BackendId::is_root);
        open || {
            let state = self.state();
            PanelId::BOTH.into_iter().any(|panel| {
                state.panel(panel).path.backend.is_root()
                    || state
                        .tabs
                        .views(panel, state.panel(panel))
                        .iter()
                        .any(|tab| tab.path.backend.is_root())
            })
        }
    }

    /// [`Engine::dispatch_mcp`]'s check before a command runs: one that sets jobs going on
    /// root's files writes there, though it opens nothing itself.
    pub(crate) fn root_command_for_call(&self, command: &Command) -> Result<(), EngineError> {
        // A panel turned to root's files since the call was judged: it is judged again.
        if judged_without_root() {
            let shown = {
                let state = self.state();
                PanelId::BOTH.map(|panel| root_connection(&state.panel(panel).path.backend))
            };
            shown
                .into_iter()
                .flatten()
                .try_for_each(|id| self.root_call_allowed(id))?;
        }
        let ops = &self.inner.ops;
        let one = |id: &JobId| ops.job(*id).ok();
        let jobs: Vec<JobSnapshot> = match command {
            Command::OpsAnswer { job, .. }
            | Command::OpsResume { job }
            | Command::QueueAssign { job, .. } => one(job).into_iter().collect(),
            Command::QueueAssignMany { jobs, .. } | Command::QueueCreate { jobs, .. } => {
                jobs.iter().filter_map(one).collect()
            }
            Command::QueueResumeAll {} => ops.jobs(),
            Command::QueueStart { list } => ops
                .entries()
                .into_iter()
                .filter(|entry| entry.list == *list)
                .map(|entry| entry.job)
                .collect(),
            _ => return Ok(()),
        };
        self.root_values_for_call(
            jobs.into_iter()
                .filter(|job| !job.state.is_finished())
                .filter_map(|job| serde_json::to_value(job.kind).ok()),
        )
    }

    /// Checks the answer of an MCP call for files as root nobody let agents read: a folder a tab
    /// keeps listed, the tabs, a job. The gate that watches the call holds the answer back until
    /// the person was asked.
    ///
    /// # Errors
    ///
    /// `root_files_ask` where no gate watches: the answer is not given.
    pub(crate) fn root_in_answer(&self, outcome: &Outcome) -> Result<(), EngineError> {
        let mut found = Vec::new();
        match outcome {
            // As long as a folder; its place says whose files it lists.
            Outcome::Listing { path, .. } => found.extend(root_connection(&path.backend)),
            _ => {
                if let Ok(value) = serde_json::to_value(outcome) {
                    named_in(&value, &mut found);
                }
            }
        }
        found.retain(|id| !self.root_read_allowed(*id));
        if found.is_empty() {
            return Ok(());
        }
        WANTS
            .try_with(|wants| {
                let named = &mut wants.borrow_mut().named;
                found.retain(|id| !named.contains(id));
                named.append(&mut found);
            })
            .map_err(|_| EngineError::Session(SessionError::RootFilesAsk))
    }

    /// Submits `spec` into the queue list `list`; every job of the engine goes through here,
    /// [`Engine::submit_jobs`] or [`Engine::submit_seen`], as the queue keeps backends of its own.
    pub(crate) fn submit_job(
        &self,
        spec: JobSpec,
        journal: Option<Arc<dyn StepJournal>>,
        list: QueueListId,
    ) -> Result<JobSnapshot, EngineError> {
        self.root_specs_for_call(std::slice::from_ref(&spec))?;
        Ok(self.inner.ops.submit_into(spec, journal, list)?)
    }

    /// [`Engine::submit_job`] for one batch.
    pub(crate) fn submit_jobs(
        &self,
        specs: Vec<JobSpec>,
        list: QueueListId,
    ) -> Result<Vec<JobSnapshot>, EngineError> {
        self.root_specs_for_call(&specs)?;
        Ok(self.inner.ops.submit_batch(specs, list)?)
    }

    /// [`Engine::submit_jobs`] for the jobs of a comparison and the files it saw.
    pub(crate) fn submit_seen(
        &self,
        specs: Vec<JobSpec>,
        seen: Arc<rc_ops::SeenFiles>,
        list: QueueListId,
    ) -> Result<Vec<JobSnapshot>, EngineError> {
        self.root_specs_for_call(&specs)?;
        Ok(self.inner.ops.submit_seen(specs, seen, list)?)
    }

    /// Whether the running MCP call may submit `specs`; checked whole before the first one runs.
    pub(crate) fn root_specs_for_call(&self, specs: &[JobSpec]) -> Result<(), EngineError> {
        if !read_guard::from_mcp() {
            return Ok(());
        }
        let specs = specs
            .iter()
            .filter_map(|spec| serde_json::to_value(&spec.kind).ok());
        self.root_values_for_call(specs)
    }

    fn root_values_for_call(&self, values: impl Iterator<Item = Value>) -> Result<(), EngineError> {
        let mut found = Vec::new();
        values.for_each(|value| named_in(&value, &mut found));
        found
            .into_iter()
            .try_for_each(|id| self.root_call_allowed(id))
    }
}

impl McpJudged {
    /// The same for a call the person allowed to write as root.
    #[must_use]
    pub fn as_root(mut self) -> Self {
        self.no_root = false;
        self
    }
}

#[cfg(test)]
#[path = "root_agents_tests.rs"]
mod tests;
