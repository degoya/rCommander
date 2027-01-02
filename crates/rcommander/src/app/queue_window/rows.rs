//! How high the rows of the queue window's list are: one line, a running job's two - its file and
//! figures under it ([`super::figures::live`]). Which rows are built, however many jobs the queue
//! holds (RC-080-45), is the list's own (`rcubes::list`).

use rc_engine::{JobSnapshot, JobState};

use crate::theme::ROW_HEIGHT;

/// The height of `job`'s row: a running job on a file has a second line.
pub fn height(job: &JobSnapshot) -> f32 {
    if job.state == JobState::Running && job.progress.current.is_some() {
        2.0 * ROW_HEIGHT
    } else {
        ROW_HEIGHT
    }
}

#[cfg(test)]
#[path = "rows_tests.rs"]
mod tests;
