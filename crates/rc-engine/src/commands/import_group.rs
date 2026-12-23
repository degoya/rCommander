//! The step the connection imports share (RC-120-24): the OpenSSH config, a Remote Desktop
//! Manager export and Total Commander's FTP connections each write their candidates through
//! [`Engine::import_group`]. Under MCP it holds every candidate that would update a connection
//! holding a secret - a changed host would move the secret's endpoint (RC-080-12) - and reports
//! it refused with `endpoint_change_needs_gui`; then it writes (or plans) and announces what
//! changed in the tree; a connection it updated lets go of its old server as after a change in
//! the window (`connection_routes.rs`). A new import calls it and cannot forget the hold.

use rc_db::connections::{ImportCandidate, ImportResult, ImportStatus, ImportTarget};

use super::connection_routes::OpenRoutes;
use crate::{ConnectionId, Engine, EngineError, TreeChange, TreeItem, read_guard};

/// The candidates of one folder of an import, the way the repository imports them.
pub(super) struct Group {
    pub(super) folders: Vec<String>,
    /// Indices into the import's entries.
    pub(super) members: Vec<usize>,
    pub(super) candidates: Vec<ImportCandidate>,
}

/// `candidate`, the entry at `at`, into the group of `folders` (ASCII case ignored); a new
/// group at the end when none has them, so the groups keep the file's order.
pub(super) fn add_to_group(
    groups: &mut Vec<Group>,
    folders: &[String],
    at: usize,
    candidate: ImportCandidate,
) {
    let same = |group: &Group| {
        group.folders.len() == folders.len()
            && group
                .folders
                .iter()
                .zip(folders)
                .all(|(one, other)| one.eq_ignore_ascii_case(other))
    };
    let index = match groups.iter().position(same) {
        Some(found) => found,
        None => {
            groups.push(Group {
                folders: folders.to_vec(),
                members: Vec::new(),
                candidates: Vec::new(),
            });
            groups.len() - 1
        }
    };
    groups[index].members.push(at);
    groups[index].candidates.push(candidate);
}

/// Where a group goes: the folder `root` at the top of the tree, the group's folders inside it.
pub(super) fn group_target(root: &str, folders: &[String]) -> ImportTarget {
    let mut path = vec![root.to_owned()];
    path.extend(folders.iter().cloned());
    ImportTarget::RootPath(path)
}

impl Engine {
    /// Imports `candidates` from `source` into `target` (with `dry_run` only the plan): under
    /// MCP a candidate that would move a stored secret's endpoint is deselected and its status
    /// is `endpoint_change_needs_gui`; a folder or connection written is announced.
    pub(super) async fn import_group(
        &self,
        source: &str,
        target: &ImportTarget,
        candidates: &mut [ImportCandidate],
        dry_run: bool,
    ) -> Result<ImportResult, EngineError> {
        let held = if read_guard::from_mcp() {
            self.hold_secret_endpoints(source, target, candidates)
                .await?
        } else {
            Vec::new()
        };
        let routes = if dry_run {
            OpenRoutes::default()
        } else {
            self.open_routes().await
        };
        let mut result = self
            .db()?
            .import_connections(source, target, candidates, dry_run)
            .await?;
        for index in held {
            result.statuses[index] = ImportStatus::Refused {
                code: "endpoint_change_needs_gui".to_owned(),
            };
        }
        let updated: Vec<ConnectionId> = result
            .statuses
            .iter()
            .filter_map(|status| match status {
                ImportStatus::Updated { id } => Some(*id),
                _ => None,
            })
            .collect();
        self.connections_changed(&updated, routes).await;
        if let (true, Some(folder)) = (result.folder_created, result.folder) {
            self.announce(TreeItem::Folder(folder), TreeChange::Created);
        }
        for status in &result.statuses {
            match status {
                ImportStatus::Created { id } => {
                    self.announce(TreeItem::Connection(*id), TreeChange::Created);
                }
                ImportStatus::Updated { id } => {
                    self.announce(TreeItem::Connection(*id), TreeChange::Updated);
                }
                _ => {}
            }
        }
        Ok(result)
    }

    /// Deselects every candidate that would update a connection holding a stored secret, or
    /// running a login script that sends one; their indices.
    async fn hold_secret_endpoints(
        &self,
        source: &str,
        target: &ImportTarget,
        candidates: &mut [ImportCandidate],
    ) -> Result<Vec<usize>, EngineError> {
        let db = self.db()?;
        let plan = db
            .import_connections(source, target, candidates, true)
            .await?;
        let mut held = Vec::new();
        for (index, status) in plan.statuses.iter().enumerate() {
            if let ImportStatus::Update { id } = status
                && self.holds_secrets(&db.connection(*id).await?).await
            {
                candidates[index].selected = false;
                held.push(index);
            }
        }
        Ok(held)
    }
}

#[cfg(test)]
#[path = "import_group_tests.rs"]
mod tests;
