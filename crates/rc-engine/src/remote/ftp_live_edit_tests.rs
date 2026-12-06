//! Editing a file on a real FTP server through a watched copy (RC-110-01), once per server on
//! plain FTP (`ftp_live_tests.rs` has the set-up): F4 fetches the file as a job into a folder of
//! its own and hands the copy to the editor of the settings (the tests start no program, they
//! note it), the watch sees a save, the question's Upload sends it up through a part file and a
//! rename, and the server then serves the new content. Named `live_ftp_ops_*`:
//! `scripts/live-servers/ftp/run.sh` runs it with the operations.

use std::{
    path::Path,
    time::{Duration, Instant},
};

use super::live_tests::{completed, live_on, read_remote};
use crate::{
    Command, Engine, ExternalProgram, Outcome, PanelId, RemoteEditInfo, RemoteEditQuestion,
    RemoteEditState, UploadChoice,
    remote_edit::test_support::{copy_of, edit_root},
    settings::EDITOR_KEY,
};

/// How long the watch may take to see a save, and an upload to end.
const LIMIT: Duration = Duration::from_secs(30);

/// The edit of `name` once `wanted` holds for it.
async fn edit_until(
    engine: &Engine,
    name: &str,
    what: &str,
    wanted: impl Fn(&RemoteEditInfo) -> bool,
) -> RemoteEditInfo {
    let started = Instant::now();
    loop {
        let edits = engine.remote_edits();
        if let Some(edit) = edits.iter().find(|edit| edit.name == name && wanted(edit)) {
            return edit.clone();
        }
        assert!(started.elapsed() < LIMIT, "{name} never {what}: {edits:?}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

#[tokio::test]
#[ignore = "live: scripts/live-servers/ftp/run.sh"]
async fn live_ftp_ops_edit_uploads_a_saved_copy() {
    let live = live_on(None, None, true).await;
    live.open(PanelId::Right).await.expect("the panel opens");
    let engine = live.engine();
    let home = live.env.home.clone();
    let name = format!("edit-{}.conf", std::process::id());
    let path = format!("{home}/{name}");
    // The server's file, put there by an upload.
    std::fs::write(live.local().join(&name), b"port=1\n").expect("local file");
    completed(
        &live
            .transfer(PanelId::Left, &[&name], &live.location(&home), false)
            .await,
    );

    let copies = tempfile::tempdir().expect("a root for the copies");
    edit_root(engine, copies.path());
    engine
        .set_protected_setting(EDITOR_KEY, &serde_json::json!("/usr/bin/gedit"))
        .await
        .expect("the editor set");
    let opened = engine
        .dispatch(Command::OpenExternal {
            panel: Some(PanelId::Right),
            path: Some(name.clone()),
            program: ExternalProgram::Editor,
            create: false,
            cursor_only: false,
        })
        .await;
    assert!(matches!(opened, Ok(Outcome::Panel(_))), "{opened:?}");
    let edit = edit_until(engine, &name, "opened", |edit| {
        edit.state == RemoteEditState::Unchanged
    })
    .await;
    assert_eq!(edit.server, super::live_tests::NAME);
    let copy = copy_of(engine, edit.id);
    assert!(copy.starts_with(copies.path()), "{}", copy.display());
    assert_eq!(std::fs::read(&copy).expect("the copy"), b"port=1\n");

    // A save, as an editor makes it: a new size and a new time.
    let time = std::fs::metadata(&copy)
        .and_then(|meta| meta.modified())
        .expect("a time")
        + Duration::from_secs(2);
    std::fs::write(&copy, b"port=2\nhost=live\n").expect("saved");
    std::fs::File::options()
        .write(true)
        .open(&copy)
        .and_then(|file| file.set_modified(time))
        .expect("its time");
    let asked = edit_until(engine, &name, "asked", |edit| edit.question.is_some()).await;
    assert_eq!(
        asked.question,
        Some(RemoteEditQuestion::Upload),
        "{asked:?}"
    );
    assert_eq!(asked.state, RemoteEditState::Changed);

    engine
        .dispatch(Command::UploadRemoteEdit {
            id: edit.id,
            choice: UploadChoice::Upload,
            always: false,
        })
        .await
        .expect("Upload");
    let ended = edit_until(engine, &name, "uploaded or stopped", |edit| {
        matches!(
            edit.state,
            RemoteEditState::Uploaded { .. } | RemoteEditState::Failed { .. }
        ) || edit.question.is_some()
    })
    .await;
    assert!(
        matches!(ended.state, RemoteEditState::Uploaded { .. }),
        "{ended:?}"
    );
    let vfs = live.vfs().await;
    assert_eq!(
        read_remote(&vfs, &path).await,
        b"port=2\nhost=live\n",
        "the server serves the change"
    );
    assert!(
        vfs.stat(Path::new(&format!("{path}.rcpart")))
            .await
            .is_err(),
        "no part file left"
    );

    engine
        .dispatch(Command::CloseRemoteEdit { id: edit.id })
        .await
        .expect("Done");
    assert!(!copy.exists(), "the copy goes with Done");
    let _ = vfs.remove_file(Path::new(&path)).await;
}
