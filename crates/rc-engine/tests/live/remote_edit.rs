//! Editing a server file through a watched copy (RC-110-01) on a real OpenSSH server: F4 fetches
//! the file into a folder of its own and starts the editor of the settings on the copy - here a
//! script that only notes the file it was handed -, a save in the copy is seen by the watch, the
//! question's Upload sends it up through a part file and a rename, and the server's own tools
//! then read the new content, its mode given back. A link on the server keeps pointing at the
//! file it led to, whose content the upload replaced.
//!
//! The copies lie where the engine puts them for the user running the tests (the unpacked
//! copies' root) and go with Done at the end of each test.

use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use rc_engine::{
    Command, ConnectionId, Engine, ExternalProgram, Outcome, PanelId, RemoteEditId, RemoteEditInfo,
    RemoteEditQuestion, RemoteEditState, UploadChoice, settings::EDITOR_KEY,
};

use crate::live::{Live, connect_trusting, connection, engine, workdir};
use crate::live_or_skip;

/// How long the watch may take to see a save, and an upload to end.
const LIMIT: Duration = Duration::from_secs(30);

/// The server every test here uses, each in a folder of its own.
const ROLE: &str = "a";

/// An "editor" that notes each file it is handed, one per line, in the returned log: the
/// program of the setting `files.editor`, which F4 starts as it would start gedit.
fn noting_editor(dir: &Path) -> (PathBuf, PathBuf) {
    use std::os::unix::fs::PermissionsExt as _;
    let log = dir.join("opened.txt");
    let script = dir.join("editor.sh");
    let shown = log.display().to_string();
    assert!(
        !shown.contains('\''),
        "a path the script can quote: {shown}"
    );
    std::fs::write(
        &script,
        format!("#!/bin/sh\nprintf '%s\\n' \"$1\" >> '{shown}'\n"),
    )
    .expect("the editor");
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).expect("executable");
    (script, log)
}

/// An engine connected to the server, the noting editor in its settings and the server in the
/// right panel; the work folder and the editor's log.
async fn editing(live: &Live, name: &str) -> (Engine, tempfile::TempDir, PathBuf) {
    let dir = workdir();
    let (engine, _db) = engine(dir.path()).await;
    let id: ConnectionId = connection(&engine, live, name, ROLE).await;
    connect_trusting(&engine, id).await;
    let (editor, log) = noting_editor(dir.path());
    engine
        .set_protected_setting(EDITOR_KEY, &serde_json::json!(editor.display().to_string()))
        .await
        .expect("the editor set");
    let shown = engine
        .dispatch(Command::ChangeDrive {
            panel: Some(PanelId::Right),
            drive: format!("server:{id}"),
        })
        .await;
    assert!(matches!(shown, Ok(Outcome::Panel(_))), "{shown:?}");
    (engine, dir, log)
}

/// The copy the editor was handed for `name`, once it was started.
async fn handed(log: &Path, name: &str) -> PathBuf {
    let started = Instant::now();
    loop {
        let lines = std::fs::read_to_string(log).unwrap_or_default();
        if let Some(line) = lines
            .lines()
            .find(|line| Path::new(line).file_name().is_some_and(|file| file == name))
        {
            return PathBuf::from(line);
        }
        assert!(started.elapsed() < LIMIT, "the editor never got {name}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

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

/// Saves `text` into the copy as an editor does: a new size and a new time.
fn save(copy: &Path, text: &str) {
    let time = std::fs::metadata(copy)
        .and_then(|meta| meta.modified())
        .expect("a time")
        + Duration::from_secs(2);
    std::fs::write(copy, text).expect("saved");
    std::fs::File::options()
        .write(true)
        .open(copy)
        .and_then(|file| file.set_modified(time))
        .expect("its time");
}

/// F4 on the server file `path` (the copy must hold `before`), a save of `after` in the copy,
/// the question's Upload: the edit once uploaded, and its copy.
async fn edit_and_upload(
    engine: &Engine,
    log: &Path,
    path: &str,
    (before, after): (&str, &str),
) -> (RemoteEditInfo, PathBuf) {
    let name = Path::new(path)
        .file_name()
        .and_then(|name| name.to_str())
        .expect("a file name")
        .to_owned();
    let opened = engine
        .dispatch(Command::OpenExternal {
            panel: Some(PanelId::Right),
            path: Some(path.to_owned()),
            program: ExternalProgram::Editor,
            create: false,
            cursor_only: false,
        })
        .await;
    assert!(matches!(opened, Ok(Outcome::Panel(_))), "{opened:?}");
    let opened = edit_until(engine, &name, "opened", |edit| {
        edit.state == RemoteEditState::Unchanged
    })
    .await;
    let copy = handed(log, &name).await;
    let folder = copy
        .parent()
        .and_then(Path::file_name)
        .and_then(|folder| folder.to_str())
        .expect("the copy's folder");
    assert!(folder.starts_with("edit-"), "{}", copy.display());
    assert_eq!(std::fs::read_to_string(&copy).expect("the copy"), before);

    save(&copy, after);
    let asked = edit_until(engine, &name, "asked", |edit| edit.question.is_some()).await;
    assert_eq!(
        asked.question,
        Some(RemoteEditQuestion::Upload),
        "{asked:?}"
    );
    assert_eq!(asked.state, RemoteEditState::Changed);
    engine
        .dispatch(Command::UploadRemoteEdit {
            id: opened.id,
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
    (ended, copy)
}

/// Done: the copy goes with its folder.
async fn done(engine: &Engine, id: RemoteEditId, copy: &Path) {
    engine
        .dispatch(Command::CloseRemoteEdit { id })
        .await
        .expect("Done");
    assert!(!copy.exists(), "the copy goes with Done");
    assert!(!copy.parent().is_some_and(Path::exists), "and its folder");
}

#[tokio::test]
#[ignore = "needs the servers of scripts/live-servers/sftp/run.sh"]
async fn f4_a_save_and_upload_put_the_change_on_the_server() {
    let live = live_or_skip!();
    let (engine, _dir, log) = editing(&live, "live-edit").await;
    let mine = live.remote_dir(ROLE, "t-edit");
    let file = format!("{mine}/app.conf");
    live.ctl(&[
        "exec",
        ROLE,
        &format!(
            "printf 'port=1\\n' > '{file}' && chmod 600 '{file}' && chown tester:tester '{file}'"
        ),
    ]);

    let (edit, copy) =
        edit_and_upload(&engine, &log, &file, ("port=1\n", "port=2\nhost=live\n")).await;
    assert_eq!(edit.path.path, Path::new(&file));
    assert_eq!(edit.server, "live-edit");
    // Read back by the server's own tools, not rCommander's.
    assert_eq!(
        live.ctl(&["exec", ROLE, &format!("cat '{file}'")]),
        "port=2\nhost=live\n"
    );
    assert_eq!(
        live.ctl(&["exec", ROLE, &format!("stat -c %a '{file}'")])
            .trim(),
        "600",
        "the mode given back after the rename"
    );
    assert_eq!(
        live.remote_names(ROLE, &mine),
        ["app.conf"],
        "no part file left"
    );
    done(&engine, edit.id, &copy).await;
}

#[tokio::test]
#[ignore = "needs the servers of scripts/live-servers/sftp/run.sh"]
async fn a_symlink_keeps_pointing_after_the_upload() {
    let live = live_or_skip!();
    let (engine, _dir, log) = editing(&live, "live-edit-link").await;
    let mine = live.remote_dir(ROLE, "t-edit-link");
    let (target, link) = (format!("{mine}/srv/site.conf"), format!("{mine}/etc/site"));
    live.ctl(&[
        "exec",
        ROLE,
        &format!(
            "mkdir -p '{mine}/srv' '{mine}/etc' && printf 'listen 80\\n' > '{target}' \
             && ln -s ../srv/site.conf '{link}' && chown -R -h tester:tester '{mine}'"
        ),
    ]);

    let (edit, copy) =
        edit_and_upload(&engine, &log, &link, ("listen 80\n", "listen 8080\n")).await;
    assert_eq!(edit.path.path, Path::new(&link), "the list names the link");
    assert_eq!(
        live.ctl(&[
            "exec",
            ROLE,
            &format!("test -L '{link}' && readlink '{link}'")
        ])
        .trim(),
        "../srv/site.conf",
        "the link is still a link, pointing where it did"
    );
    assert_eq!(
        live.ctl(&["exec", ROLE, &format!("cat '{target}'")]),
        "listen 8080\n",
        "the file it leads to holds the change"
    );
    assert_eq!(
        live.remote_names(ROLE, &format!("{mine}/srv")),
        ["site.conf"],
        "no part file left"
    );
    assert_eq!(live.remote_names(ROLE, &format!("{mine}/etc")), ["site"]);
    done(&engine, edit.id, &copy).await;
}
