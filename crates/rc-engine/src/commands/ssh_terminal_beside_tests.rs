//! Another connection over a running shell on a server opens beside it, in a tab of its own
//! (RC-120-77).

use rc_remote::testkit::{ShellServer, host_key_a};
use rc_vfs::VfsPath;

use super::{
    server_tests::{disk, on, serve},
    tests::{Harness, add_server, harness_serving, open_ssh, opened},
};
use crate::{Command, ConnectionId, Engine, OpenTabRequest, PanelId, PanelView, TabView};

/// The harness's server and a second one, `other`.
async fn two(disk: &tempfile::TempDir) -> (Harness, ShellServer, ConnectionId) {
    let h = harness_serving(Some(serve(disk))).await;
    let server = ShellServer::start_serving(host_key_a(), Some(serve(disk))).await;
    let other = add_server(&h.engine, &h.db, "other", &server).await;
    (h, server, other)
}

fn tabs(engine: &Engine) -> Vec<TabView> {
    engine.tabs(PanelId::Left)
}

#[tokio::test]
async fn a_shell_on_another_server_opens_in_a_tab_of_its_own() {
    let disk = disk();
    let (h, _server, other) = two(&disk).await;
    let first = opened(h.engine.dispatch(open_ssh(h.id, None)).await);
    assert_eq!(tabs(&h.engine).len(), 1, "a tab with files is used");
    let before = tabs(&h.engine)[0].id;

    let second = opened(h.engine.dispatch(open_ssh(other, None)).await);
    let now = tabs(&h.engine);
    assert_eq!(now.len(), 2);
    assert!(now[1].active);
    assert_eq!(
        [now[0].title.as_str(), now[1].title.as_str()],
        ["box", "other"]
    );
    assert_eq!(
        h.engine.shown_terminal(PanelId::Left),
        Some(second.terminal)
    );
    assert!(
        !h.engine
            .terminal_info(first.terminal)
            .expect("the first")
            .state
            .is_exited(),
        "the first session runs on"
    );
    assert_eq!(
        h.engine.server_shell_beside(PanelId::Left, h.id),
        Some(first.terminal),
        "picked again, its shell is found in its tab"
    );
    h.engine
        .dispatch(Command::ShowTerminal {
            terminal: first.terminal,
        })
        .await
        .expect("shown");
    assert_eq!(h.engine.state().active_tab(PanelId::Left), before);

    let third = opened(h.engine.dispatch(open_ssh(h.id, None)).await);
    assert_eq!(tabs(&h.engine).len(), 2, "the same server keeps its tab");
    assert_ne!(third.terminal, first.terminal);
}

/// The files of another server (drive bar, favorites, "Open in panel") while a server's shell is
/// shown: they were listed behind the terminal, so nothing seemed to happen.
#[tokio::test]
async fn files_of_another_server_open_in_a_tab_of_their_own() {
    let disk = disk();
    let (h, _server, other) = two(&disk).await;
    let first = opened(h.engine.dispatch(open_ssh(h.id, None)).await);
    h.engine
        .dispatch(Command::ChangeDrive {
            panel: None,
            drive: format!("server:{other}"),
        })
        .await
        .expect("the other server");
    let now = tabs(&h.engine);
    assert_eq!(now.len(), 2);
    let shown = h.engine.panel(PanelId::Left);
    assert_eq!(shown.view, PanelView::Files);
    assert_eq!(shown.path, on(other, "/home/tester"));
    assert!(
        h.engine
            .terminal_info(first.terminal)
            .is_some_and(|info| !info.state.is_exited())
    );
}

#[tokio::test]
async fn a_quick_connection_opens_in_a_tab_of_its_own() {
    let disk = disk();
    let (h, server, _other) = two(&disk).await;
    opened(h.engine.dispatch(open_ssh(h.id, None)).await);
    h.engine
        .dispatch(Command::QuickConnect(crate::QuickConnectRequest {
            host: "127.0.0.1".into(),
            port: Some(server.port),
            user: "tester".into(),
            password: Some(rc_remote::testkit::PASSWORD.into()),
            ..crate::QuickConnectRequest::default()
        }))
        .await
        .expect("connected");
    assert_eq!(tabs(&h.engine).len(), 2);
    assert_eq!(h.engine.panel(PanelId::Left).view, PanelView::Files);
}

/// A connection that fails leaves no empty tab.
#[tokio::test]
async fn a_failed_connection_opens_no_tab() {
    let disk = disk();
    let (h, server, other) = two(&disk).await;
    opened(h.engine.dispatch(open_ssh(h.id, None)).await);
    drop(server);
    assert!(h.engine.dispatch(open_ssh(other, None)).await.is_err());
    assert_eq!(tabs(&h.engine).len(), 1);
    assert_eq!(h.engine.panel(PanelId::Left).view, PanelView::Terminal);
}

/// A folder of this machine chosen over a server's shell shows at once, in the same tab.
#[tokio::test]
async fn a_local_folder_over_a_server_shell_shows_its_files() {
    let disk = disk();
    let h = harness_serving(Some(serve(&disk))).await;
    let info = opened(h.engine.dispatch(open_ssh(h.id, None)).await);
    h.engine
        .dispatch(Command::Navigate {
            panel: None,
            path: disk.path().to_string_lossy().into_owned(),
        })
        .await
        .expect("navigates");
    let shown = h.engine.panel(PanelId::Left);
    assert_eq!(
        (shown.view, shown.path),
        (PanelView::Files, VfsPath::local(disk.path()))
    );
    assert_eq!(h.engine.shown_terminal(PanelId::Left), Some(info.terminal));
}

/// A folder from the command line while the restored tab shows a server's shell (RC-120-73): the
/// window opens a tab and goes there; the shell keeps its own.
#[tokio::test]
async fn a_local_folder_opens_beside_the_shell_in_a_tab_of_its_own() {
    let disk = disk();
    let h = harness_serving(Some(serve(&disk))).await;
    let shell = opened(h.engine.dispatch(open_ssh(h.id, None)).await);
    let local = tempfile::tempdir().expect("temp dir");
    let written = local.path().to_string_lossy().replace('\\', "/");
    for command in [
        Command::OpenTab(OpenTabRequest::default()),
        Command::Navigate {
            panel: None,
            path: format!("file:///{}", written.trim_start_matches('/')),
        },
    ] {
        h.engine.dispatch(command).await.expect("shown");
    }
    assert_eq!(tabs(&h.engine).len(), 2);
    let shown = h.engine.panel(PanelId::Left);
    assert_eq!(shown.view, PanelView::Files);
    assert_eq!(shown.path, VfsPath::local(local.path()));
    let info = h.engine.terminal_info(shell.terminal).expect("the shell");
    assert!(!info.state.is_exited(), "the shell runs on in its tab");
}
