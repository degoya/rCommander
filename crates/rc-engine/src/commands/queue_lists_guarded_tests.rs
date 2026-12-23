//! What a saved list keeps of the guard its jobs run under (RC-130-21).

use rc_vfs::{BackendId, VfsPath};

use super::{copy, create, engine_in, run};
use crate::{Command, Outcome};

/// Whether each job a load answered is a guarded one, in order.
fn guarded(outcome: &Outcome) -> Vec<bool> {
    let Outcome::QueueLoaded {
        jobs, unloadable, ..
    } = outcome
    else {
        panic!("loaded, got {outcome:?}");
    };
    assert!(unloadable.is_empty(), "{unloadable:?}");
    jobs.iter().map(|job| job.options.read_guarded).collect()
}

/// RC-130-21: a list saved through MCP holds guarded jobs only, the window's among them, and they
/// stay so when the start or the window loads it; a list the person saved stays as it was.
#[tokio::test]
async fn a_saved_list_keeps_the_options_of_its_jobs() {
    let dir = tempfile::tempdir().expect("temp dir");
    let root = dir.path();
    let saved = {
        let engine = engine_in(root).await;
        let list = create(&engine, "Source").await;
        let spec = copy(
            VfsPath::local(root.join("a.txt")),
            VfsPath::local(root.join("out")),
        );
        let job = engine
            .ops()
            .submit_into(spec, None, list)
            .expect("held by the stopped list");
        assert!(!job.options.read_guarded, "the window's");
        let save = |name: &str| Command::QueueSave {
            list,
            name: Some(name.into()),
            restore_on_start: true,
        };
        run(&engine, save("By the person")).await;
        let Ok(Outcome::QueueSaved { saved, left_out }) =
            engine.dispatch_mcp(save("Through MCP")).await
        else {
            panic!("saved");
        };
        assert!(left_out.is_empty(), "{left_out:?}");
        saved.id
    };

    let engine = engine_in(root).await;
    let restored = engine.restore_queue_lists().await.expect("restored");
    let mut found: Vec<(String, Vec<bool>)> = restored
        .iter()
        .map(|outcome| match outcome {
            Outcome::QueueLoaded { list, .. } => (list.name.clone(), guarded(outcome)),
            other => panic!("loaded, got {other:?}"),
        })
        .collect();
    found.sort();
    assert_eq!(
        found,
        [
            ("By the person".to_owned(), vec![false]),
            ("Through MCP".to_owned(), vec![true]),
        ]
    );
    let loaded = run(&engine, Command::QueueLoad { saved }).await;
    assert_eq!(guarded(&loaded), [true], "loaded by the window");
}

/// RC-130-21: a guarded job for files as root is not loaded, whoever loads the list.
#[tokio::test]
async fn a_guarded_job_on_root_s_files_is_not_loaded() {
    let dir = tempfile::tempdir().expect("temp dir");
    let root = dir.path();
    let engine = engine_in(root).await;
    let server = VfsPath {
        backend: BackendId::Sftp {
            connection_id: 7,
            root: true,
        },
        path: "/etc".into(),
    };
    let mut spec = copy(VfsPath::local(root.join("a.txt")), server);
    spec.options.read_guarded = true;
    let text = serde_json::to_string(&spec).expect("json");
    let db = engine.db().expect("db");
    let saved = db.save_queue("Root", true, &[text]).await.expect("saved");
    let Outcome::QueueLoaded {
        jobs, unloadable, ..
    } = run(&engine, Command::QueueLoad { saved: saved.id }).await
    else {
        panic!("loaded");
    };
    assert!(jobs.is_empty(), "{jobs:?}");
    assert_eq!(unloadable[0].code, "root_files_off");
}
