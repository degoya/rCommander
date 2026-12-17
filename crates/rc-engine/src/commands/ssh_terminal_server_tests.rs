//! A panel that turns from a shell on a server to its files shows that server's, whatever folder
//! the tab showed before (RC-120-75).

use rc_remote::testkit::SftpServe;
use rc_vfs::{BackendId, VfsPath};

use super::tests::{eventually, harness, harness_serving, open_ssh, opened};
use crate::{
    Command, ConnectionId, ConnectionPatch, Engine, EngineError, Outcome, PanelId, PanelSnapshot,
    PanelView, TermId, settings::PANEL_FOLLOWS_KEY,
};

/// The served disk: `home/tester`, `srv/www` and `root`.
pub(super) fn disk() -> tempfile::TempDir {
    let disk = tempfile::tempdir().expect("temp dir");
    for dir in ["home/tester", "srv/www", "root"] {
        std::fs::create_dir_all(disk.path().join(dir)).expect("a folder");
    }
    disk
}

pub(super) fn serve(disk: &tempfile::TempDir) -> SftpServe {
    SftpServe {
        home: "/home/tester".to_owned(),
        ..SftpServe::new(disk.path())
    }
}

pub(super) fn on(id: ConnectionId, path: &str) -> VfsPath {
    VfsPath {
        backend: BackendId::sftp(id.0),
        path: path.into(),
    }
}

async fn toggle(engine: &Engine) -> Result<PanelSnapshot, EngineError> {
    match engine
        .dispatch(Command::ToggleTerminal { panel: None })
        .await?
    {
        Outcome::Panel(snapshot) => Ok(snapshot),
        other => panic!("a panel, got {other:?}"),
    }
}

/// The shell of `terminal` reports `folder` as a server's does: OSC 7 with its own host name.
async fn report(engine: &Engine, terminal: TermId, folder: &str) {
    engine
        .dispatch(Command::SendInput {
            terminal,
            text: format!("\x1b]7;file://web01.example.org{folder}\x07"),
        })
        .await
        .expect("input");
    let session = engine.terminal_session(terminal).expect("session");
    eventually("the server's folder report", || {
        session.reported_folder().as_deref() == Some(std::path::Path::new(folder))
    })
    .await;
}

#[tokio::test]
async fn files_of_a_server_shell_are_the_servers_and_the_way_back_is_the_same_shell() {
    let disk = disk();
    let h = harness_serving(Some(serve(&disk))).await;
    let info = opened(h.engine.dispatch(open_ssh(h.id, None)).await);

    let files = toggle(&h.engine).await.expect("the files");
    assert_eq!(files.view, PanelView::Files);
    assert_eq!(
        files.path,
        on(h.id, "/home/tester"),
        "the shell said nothing: the login's home"
    );

    let back = toggle(&h.engine).await.expect("the terminal");
    assert_eq!(back.view, PanelView::Terminal);
    assert_eq!(
        h.engine.shown_terminal(PanelId::Left),
        Some(info.terminal),
        "the same shell"
    );
    assert_eq!(h.engine.panel_terminals(PanelId::Left).len(), 1);
    assert!(h.server.lines().is_empty(), "no cd is typed into it");

    report(&h.engine, info.terminal, "/srv/www").await;
    let files = toggle(&h.engine).await.expect("the files");
    assert_eq!(files.path, on(h.id, "/srv/www"), "the folder it reported");
}

#[tokio::test]
async fn the_start_directory_comes_before_the_home() {
    let disk = disk();
    let h = harness_serving(Some(serve(&disk))).await;
    h.engine
        .dispatch(Command::UpdateConnection {
            id: h.id,
            patch: ConnectionPatch {
                start_directory: Some("/srv".into()),
                ..ConnectionPatch::default()
            },
        })
        .await
        .expect("changed");
    opened(h.engine.dispatch(open_ssh(h.id, None)).await);
    let files = toggle(&h.engine).await.expect("the files");
    assert_eq!(files.path, on(h.id, "/srv"));
}

/// `terminal.panel_follows` off: not the shell's folder, but still the shell's server.
#[tokio::test]
async fn the_setting_chooses_the_folder_never_the_server() {
    let disk = disk();
    let h = harness_serving(Some(serve(&disk))).await;
    h.engine
        .dispatch(Command::SetSetting {
            key: PANEL_FOLLOWS_KEY.into(),
            value: false.into(),
        })
        .await
        .expect("set");
    let info = opened(h.engine.dispatch(open_ssh(h.id, None)).await);
    report(&h.engine, info.terminal, "/srv/www").await;
    let files = toggle(&h.engine).await.expect("the files");
    assert_eq!(files.path, on(h.id, "/home/tester"));
}

/// After `sudo -i` the shell stands where SFTP, still the login user, may not read.
#[cfg(unix)]
#[tokio::test]
async fn a_folder_the_login_may_not_read_shows_the_nearest_one_with_a_hint() {
    use std::os::unix::fs::PermissionsExt as _;
    let disk = disk();
    let closed = disk.path().join("srv/www");
    std::fs::set_permissions(&closed, std::fs::Permissions::from_mode(0o000)).expect("closed");
    let h = harness_serving(Some(serve(&disk))).await;
    let info = opened(h.engine.dispatch(open_ssh(h.id, None)).await);
    report(&h.engine, info.terminal, "/srv/www/private").await;
    let mut events = h.engine.subscribe();
    let files = toggle(&h.engine).await;
    std::fs::set_permissions(&closed, std::fs::Permissions::from_mode(0o755)).expect("opened");
    assert_eq!(files.expect("no error").path, on(h.id, "/srv"));
    let hint = crate::EngineEvent::Terminal {
        terminal: info.terminal,
        change: crate::TerminalChange::FolderRefused,
    };
    assert!(std::iter::from_fn(|| events.try_recv().ok()).any(|event| event == hint));
}

/// A server without SFTP: an error, and the terminal stays - never another place's files.
#[tokio::test]
async fn a_server_without_sftp_keeps_its_terminal() {
    let h = harness().await;
    opened(h.engine.dispatch(open_ssh(h.id, None)).await);
    assert!(toggle(&h.engine).await.is_err());
    assert_eq!(h.engine.panel(PanelId::Left).view, PanelView::Terminal);
}
