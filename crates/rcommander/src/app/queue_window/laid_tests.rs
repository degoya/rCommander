use rc_engine::{JobId, JobKind, JobOptions, JobSnapshot, JobState, Progress, QueueEntry, VfsPath};

use super::QueueWindow;
use crate::{i18n::t, theme::ROW_HEIGHT};

/// A copy into `target`, job `id`, waiting.
fn copy(id: JobId, target: VfsPath) -> QueueEntry {
    QueueEntry {
        job: JobSnapshot {
            id,
            kind: JobKind::Copy {
                sources: vec![VfsPath::local("/src/a.txt")],
                target,
            },
            options: JobOptions::default(),
            state: JobState::Queued,
            progress: Progress::default(),
            question: None,
            asked: 0,
            skipped: 0,
            failures: Vec::new(),
            report: None,
            resumable: false,
            batch: None,
        },
        lane: None,
        place: None,
        list: 0,
        at_once: false,
    }
}

/// RC-120-28: the lanes and heights are laid down with the entries, one each, and a row is
/// measured again when its job's progress comes in.
#[test]
fn lanes_and_heights_are_laid_down_with_the_entries() {
    let mut window = QueueWindow::default();
    let at_once = QueueEntry {
        at_once: true,
        ..copy(2, VfsPath::local("/out"))
    };
    window.set_entries(vec![copy(1, VfsPath::local("/out")), at_once], &[]);
    assert_eq!(
        window.lanes,
        vec![
            t!("queue.lane_local").to_owned(),
            t!("queue.at_once").to_owned()
        ]
    );
    assert_eq!(window.heights, vec![ROW_HEIGHT, ROW_HEIGHT]);
    assert!(window.tall.is_empty(), "every row has one line");

    let running = &mut window.entries[0].job;
    running.state = JobState::Running;
    running.progress.current = Some(VfsPath::local("/src/a.txt"));
    window.measure(1);
    assert_eq!(window.heights, vec![2.0 * ROW_HEIGHT, ROW_HEIGHT]);
    assert_eq!(window.tall, [1, 1], "one with two lines up to each");
    window.measure(99);
    assert_eq!(window.heights.len(), 2, "a job not listed changes nothing");

    window.set_entries(Vec::new(), &[]);
    assert!(window.lanes.is_empty() && window.heights.is_empty() && window.tall.is_empty());
}
