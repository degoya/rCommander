//! A shell on a real server and the files beside it: turning back to the files shows the shell's
//! own server (RC-120-75), root's folder the nearest one the login may read; a second server's
//! shell and files open in tabs of their own, the first shell running on (RC-120-77).

use std::path::Path;

use rc_engine::{
    Command, ConnectionId, Engine, Outcome, PanelId, PanelSnapshot, PanelView, TermId,
};
use rc_vfs::BackendId;

use crate::live::{connect_trusting, connection, engine, workdir};
use crate::live_or_skip;
use crate::terminal::{open, shell_answers, type_in};

async fn toggle(engine: &Engine) -> PanelSnapshot {
    let turned = engine
        .dispatch(Command::ToggleTerminal { panel: None })
        .await;
    let Ok(Outcome::Panel(snapshot)) = turned else {
        panic!("a panel, got {turned:?}");
    };
    snapshot
}

fn shows_files(panel: &PanelSnapshot, id: ConnectionId, folder: &str) {
    assert_eq!(panel.view, PanelView::Files);
    assert_eq!(panel.path.backend, BackendId::sftp(id.0));
    assert_eq!(panel.path.path, Path::new(folder));
}

/// The shell prints the report a server's shell integration does, with the server's host name;
/// `word`, new on the screen, says it has.
async fn report(engine: &Engine, terminal: TermId, folder: &str, word: &str) {
    let line = format!("printf '\\033]7;file://%s{folder}\\033\\\\' \"$(hostname)\"\r");
    type_in(engine, terminal, &line).await;
    shell_answers(engine, terminal, word).await;
}

#[tokio::test]
#[ignore = "needs the servers of scripts/live-servers/sftp/run.sh"]
async fn a_server_shell_has_its_own_servers_files_and_a_second_server_its_own_tab() {
    let live = live_or_skip!();
    let dir = workdir();
    let (engine, _db) = engine(dir.path()).await;
    let a = connection(&engine, &live, "live-a", "a").await;
    connect_trusting(&engine, a).await;
    let b = connection(&engine, &live, "live-b", "b").await;
    connect_trusting(&engine, b).await;

    let on_a = open(&engine, a, 30, 100).await;
    shell_answers(&engine, on_a, "READY").await;
    shows_files(&toggle(&engine).await, a, "/home/tester");
    assert_eq!(toggle(&engine).await.view, PanelView::Terminal);
    assert_eq!(engine.shown_terminal(PanelId::Left), Some(on_a));
    report(&engine, on_a, "/srv/readonly", "SRV").await;
    shows_files(&toggle(&engine).await, a, "/srv/readonly");
    toggle(&engine).await;
    report(&engine, on_a, "/root", "ROOT").await;
    shows_files(&toggle(&engine).await, a, "/");
    toggle(&engine).await;

    let on_b = open(&engine, b, 30, 100).await;
    shell_answers(&engine, on_b, "SECOND").await;
    let tabs = engine.tabs(PanelId::Left);
    let titles: Vec<&str> = tabs.iter().map(|tab| tab.title.as_str()).collect();
    assert_eq!(titles, ["live-a", "live-b"]);
    shell_answers(&engine, on_a, "STILL").await;
    shows_files(&toggle(&engine).await, b, "/home/tester");
}
