//! What a row of the queue window shows that changes only with the entries (RC-120-28): each
//! job's lane and the row's height, laid down when the queue is read and when a job's progress
//! comes in, not worked out for every entry at every frame (`view.rs`).

use rc_engine::{Drive, JobId, QueueEntry, VfsPath, drive_of};
use rcubes::list::count_tall;

use super::{QueueWindow, rows};
use crate::{i18n::t, theme::ROW_HEIGHT};

impl QueueWindow {
    /// `entries` from now on, with their lanes - named by `drives` - and their heights.
    pub(super) fn set_entries(&mut self, entries: Vec<QueueEntry>, drives: &[Drive]) {
        self.lanes = entries.iter().map(|entry| lane(drives, entry)).collect();
        self.heights = entries
            .iter()
            .map(|entry| rows::height(&entry.job))
            .collect();
        self.entries = entries;
        self.count_tall();
    }

    /// The row of `job` measured again after its progress came in: a running job on a file has
    /// a second line.
    pub(in crate::app) fn measure(&mut self, job: JobId) {
        let Some(at) = self.entries.iter().position(|entry| entry.job.id == job) else {
            return;
        };
        if let (Some(entry), Some(height)) = (self.entries.get(at), self.heights.get_mut(at)) {
            let now = rows::height(&entry.job);
            if now != *height {
                *height = now;
                self.count_tall();
            }
        }
    }

    fn count_tall(&mut self) {
        self.tall = count_tall(self.heights.iter().map(|height| *height > ROW_HEIGHT));
    }
}

/// A job's lane as its column shows it. A job run at once waits for no lane: the column marks
/// its group (RC-010-25).
fn lane(drives: &[Drive], entry: &QueueEntry) -> String {
    if entry.at_once {
        return t!("queue.at_once").to_owned();
    }
    entry
        .job
        .kind
        .lane()
        .map(|path| lane_label(drives, path))
        .unwrap_or_default()
}

/// The lane a job writes to: the local file systems as one, a server or a share by its drive
/// bar label.
fn lane_label(drives: &[Drive], path: &VfsPath) -> String {
    if path.backend == rc_vfs::BackendId::Local {
        return t!("queue.lane_local").to_owned();
    }
    drive_of(drives, path).map_or_else(
        || rc_engine::shown_path(path).display().to_string(),
        |drive| drive.label.clone(),
    )
}

#[cfg(test)]
#[path = "laid_tests.rs"]
mod tests;
