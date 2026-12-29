use rc_engine::{
    Command, JobChange, JobId, JobKind, JobOptions, JobSnapshot, JobState, PanelId, Progress,
    VfsPath,
};

use super::{FollowUp, Submitted};
use crate::app::{Effect, harness::Harness};

fn job(id: JobId, state: JobState, batch: Option<u64>) -> JobSnapshot {
    JobSnapshot {
        id,
        kind: JobKind::Copy {
            sources: vec![VfsPath::local(format!("/src/{id}.txt"))],
            target: VfsPath::local("/dst"),
        },
        options: JobOptions::default(),
        state,
        progress: Progress::default(),
        question: None,
        asked: 0,
        skipped: 0,
        failures: Vec::new(),
        report: None,
        resumable: false,
        batch,
    }
}

/// The `panel.reread` commands among `effects`.
fn refreshes(effects: &[Effect]) -> usize {
    effects
        .iter()
        .map(|effect| match effect {
            Effect::Dispatch(_, commands) => commands
                .iter()
                .filter(|command| matches!(command, Command::Reread { .. }))
                .count(),
            _ => 0,
        })
        .sum()
}

fn finished() -> JobChange {
    JobChange::Finished {
        state: JobState::Completed,
    }
}

/// RC-080-45: the jobs of one batch read both panels again once, when the last one is over -
/// not twice per job.
#[tokio::test]
async fn the_panels_are_read_again_once_per_batch() {
    let root = tempfile::tempdir().expect("temp dir");
    let mut harness = Harness::headless(root.path()).await;
    for id in [901, 902, 903] {
        let snapshot = job(id, JobState::Running, Some(7));
        let jobs = &mut harness.app.file_ops.jobs;
        let _ = jobs.adopt(snapshot, PanelId::Left, FollowUp::Refresh, id == 901);
    }
    assert_eq!(refreshes(&harness.app.on_job(901, finished())), 0);
    assert_eq!(refreshes(&harness.app.on_job(903, finished())), 0);
    assert_eq!(
        refreshes(&harness.app.on_job(902, finished())),
        2,
        "both panels, once"
    );
    let snapshot = job(904, JobState::Running, None);
    let jobs = &mut harness.app.file_ops.jobs;
    let _ = jobs.adopt(snapshot, PanelId::Left, FollowUp::Refresh, true);
    assert_eq!(
        refreshes(&harness.app.on_job(904, finished())),
        2,
        "a job of no batch is its own"
    );
}

/// A batch whose jobs were all over before the window adopted them reads the panels again
/// once; one job of it still running holds the reading back until it ends.
#[tokio::test]
async fn a_batch_over_at_once_reads_the_panels_again_once() {
    let root = tempfile::tempdir().expect("temp dir");
    let mut harness = Harness::headless(root.path()).await;
    let submitted = |snapshots: Vec<JobSnapshot>| Submitted {
        panel: PanelId::Left,
        follow: FollowUp::Refresh,
        background: false,
        folders: Vec::new(),
        result: Ok(snapshots),
        detail: None,
        refused: None,
        asked: None,
        last_copies: None,
    };
    let over: Vec<JobSnapshot> = (1..=50)
        .map(|id| job(1000 + id, JobState::Completed, Some(8)))
        .collect();
    assert_eq!(refreshes(&harness.app.submitted(submitted(over))), 2);
    let mixed = vec![
        job(2001, JobState::Completed, Some(9)),
        job(2002, JobState::Running, Some(9)),
    ];
    assert_eq!(refreshes(&harness.app.submitted(submitted(mixed))), 0);
    let jobs = &harness.app.file_ops.jobs;
    assert_eq!(jobs.foreground().map(|job| job.id()), Some(2002));
    assert_eq!(refreshes(&harness.app.on_job(2002, finished())), 2);
}

/// RC-120-26: a job whose only failures are notes - copied, but without the time or the zone -
/// names the note in the status line, not files that "failed".
#[tokio::test]
async fn a_note_is_named_not_counted_as_failed() {
    let root = tempfile::tempdir().expect("temp dir");
    let mut harness = Harness::headless(root.path()).await;
    let mut snapshot = job(905, JobState::Running, None);
    snapshot.failures.push(rc_engine::Failure {
        path: VfsPath::local("/src/905.txt"),
        code: "attributes_not_kept".to_owned(),
        message: String::new(),
        target: None,
        said: None,
        reason: None,
    });
    let jobs = &mut harness.app.file_ops.jobs;
    let _ = jobs.adopt(snapshot, PanelId::Left, FollowUp::Refresh, true);
    let _ = harness.app.on_job(905, finished());
    assert_eq!(
        harness.app.pane(PanelId::Left).error.as_deref(),
        Some(crate::i18n::error_text("attributes_not_kept").as_str())
    );
}

/// Runs the commands of `effects` on the engine, as the window does.
async fn perform(harness: &mut Harness, effects: Vec<Effect>) {
    for effect in effects {
        let Effect::Dispatch(_, commands) = effect else {
            continue;
        };
        for command in commands {
            let done = harness.app.engine().dispatch(command).await;
            done.expect("dispatched");
        }
    }
    harness.settle().await;
}

/// The left panel's state once its flat view is read.
async fn settled(harness: &Harness) -> rc_engine::PanelState {
    for _ in 0..500 {
        let state = harness.app.engine().panel(PanelId::Left);
        if state.flat.as_ref().is_none_or(|flat| !flat.loading) {
            return state;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    panic!("the flat view did not finish");
}

/// RC-130-35: a job from a hit list that is over leaves the list in the panel: the copied file
/// is deselected, the rest of the selection and the cursor stay.
#[tokio::test]
async fn a_finished_job_leaves_the_hit_list_in_the_panel() {
    let root = tempfile::tempdir().expect("temp dir");
    std::fs::create_dir(root.path().join("sub")).expect("mkdir");
    for name in ["a.txt", "sub/b.txt", "sub/c.txt"] {
        std::fs::write(root.path().join(name), b"x").expect("write");
    }
    let mut harness = Harness::headless(root.path()).await;
    let left = Some(PanelId::Left);
    let feed = Command::FeedPaths {
        panel: left,
        root: None,
        paths: vec!["a.txt".into(), "sub/b.txt".into(), "sub/c.txt".into()],
        groups: Vec::new(),
        seen: Vec::new(),
    };
    perform(
        &mut harness,
        vec![Effect::Dispatch(PanelId::Left, vec![feed])],
    )
    .await;
    settled(&harness).await;
    let nested = |name: &str| {
        let path = std::path::Path::new("sub").join(name);
        path.display().to_string()
    };
    let (b, c) = (nested("b.txt"), nested("c.txt"));
    let choose = vec![
        Command::ToggleSelection {
            panel: left,
            names: vec!["a.txt".into(), b],
        },
        Command::SetCursor {
            panel: left,
            target: rc_engine::CursorTarget::Name(c.clone()),
        },
    ];
    perform(&mut harness, vec![Effect::Dispatch(PanelId::Left, choose)]).await;

    let mut copy = job(906, JobState::Running, None);
    copy.kind = JobKind::Copy {
        sources: vec![VfsPath::local(root.path().join("sub").join("b.txt"))],
        target: VfsPath::local("/dst"),
    };
    let jobs = &mut harness.app.file_ops.jobs;
    let _ = jobs.adopt(
        copy,
        PanelId::Left,
        FollowUp::Transfer { deselect: true },
        true,
    );
    let effects = harness.app.on_job(906, finished());
    perform(&mut harness, effects).await;
    let state = settled(&harness).await;
    assert!(state.flat.is_some(), "the hits are still shown");
    assert_eq!(state.entries.len(), 3);
    assert_eq!(state.cursor_entry().map(|entry| &entry.name), Some(&c));
    let kept: Vec<String> = state.selection.iter().cloned().collect();
    assert_eq!(kept, ["a.txt"]);
}
