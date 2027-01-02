use rc_engine::{JobKind, JobOptions, JobSnapshot, JobState, Progress, VfsPath};

use super::height;
use crate::{app::queue_window::figures::live, theme::ROW_HEIGHT};

#[test]
fn a_running_job_on_a_file_has_two_lines() {
    let mut job = JobSnapshot {
        id: 1,
        kind: JobKind::Mkdir {
            path: VfsPath::local("/new"),
        },
        options: JobOptions::default(),
        state: JobState::Running,
        progress: Progress::default(),
        question: None,
        asked: 0,
        skipped: 0,
        failures: Vec::new(),
        report: None,
        resumable: false,
        batch: None,
    };
    // Two lines exactly where the row draws its file under its path.
    let lines = |job: &JobSnapshot| (height(job) / ROW_HEIGHT, live(job).is_some());
    assert_eq!(lines(&job), (1.0, false));
    job.progress.current = Some(VfsPath::local("/a.txt"));
    assert_eq!(lines(&job), (2.0, true));
    job.state = JobState::Paused;
    assert_eq!(lines(&job), (1.0, false));
}
