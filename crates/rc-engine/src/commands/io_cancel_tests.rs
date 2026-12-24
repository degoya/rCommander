//! `panel.cancel_io`: this machine's drives (RC-080-04) and the waits for a server (RC-130-39).

use std::{
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use async_trait::async_trait;
use rc_vfs::{BackendId, Entry, MemoryFs, Vfs, VfsPath, testing::Forward};

use super::super::jump_test_support::Bench;
use super::IO_STALL;
use crate::read_guard::as_mcp;
use crate::test_support::{engine, engine_with_db};
use crate::{
    AuthMethod, Command, ConnectionDraft, ConnectionId, ConnectionKind, Engine, EngineError,
    Outcome, PanelId, SortOrder,
};

/// With nothing waiting, Escape's command changes nothing: the panel is where it was.
#[tokio::test]
async fn cancel_io_with_nothing_waiting_leaves_the_panel() {
    let (_root, engine) = engine(&[]).await;
    assert!(!engine.io_stalled());
    let answer = engine
        .dispatch(Command::CancelIo {
            panel: Some(PanelId::Right),
        })
        .await
        .expect("cancel");
    let Outcome::Panel(snapshot) = answer else {
        panic!("a panel, got {answer:?}");
    };
    assert_eq!(snapshot.panel, PanelId::Right);
    assert_eq!(snapshot.path.backend, rc_vfs::BackendId::Local);
    assert!(!engine.io_stalled());
}

/// The panels' backend answers to the engine's switch: a listing after a cancel runs as usual.
#[tokio::test]
async fn the_panels_list_as_usual_after_a_cancel() {
    let (root, engine) = engine(&[]).await;
    std::fs::write(root.path().join("a.txt"), b"a").expect("write");
    assert_eq!(engine.inner.io_cancel.cancel(), 0);
    let listed = engine
        .dispatch(Command::ListDir {
            panel: None,
            path: Some(root.path().display().to_string()),
        })
        .await
        .expect("list");
    let Outcome::Listing { entries, .. } = listed else {
        panic!("a listing, got {listed:?}");
    };
    assert!(entries.iter().any(|entry| entry.name == "a.txt"));
}

/// A server that takes connections and never says a word; it lives as long as the listener.
fn silent_server() -> (std::net::TcpListener, u16) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = listener.local_addr().expect("address").port();
    (listener, port)
}

/// The anonymous FTP connection to `port`, opening in `start`.
async fn ftp_connection(engine: &Engine, port: u16, start: Option<&str>) -> ConnectionId {
    let draft = ConnectionDraft {
        kind: ConnectionKind::Ftp,
        port: Some(i64::from(port)),
        auth_method: AuthMethod::Anonymous,
        start_directory: start.map(str::to_owned),
        ..ConnectionDraft::new("silent", "127.0.0.1")
    };
    let created = engine
        .dispatch(Command::CreateConnection {
            folder_id: None,
            connection: draft,
        })
        .await;
    match created {
        Ok(Outcome::Connection { connection }) => connection.id,
        other => panic!("a connection, got {other:?}"),
    }
}

fn change(id: ConnectionId) -> Command {
    Command::ChangeDrive {
        panel: Some(PanelId::Left),
        drive: format!("server:{id}"),
    }
}

/// Runs `call`, sends the window's Escape once it waits long enough, and answers its error's code;
/// fails when nothing Escape could stop waits, or `call` goes on after it.
async fn stopped<T: Send + 'static>(
    engine: &Engine,
    call: impl Future<Output = Result<T, EngineError>> + Send + 'static,
) -> &'static str {
    let running = tokio::spawn(call);
    for _ in 0..500 {
        if engine.io_stalled() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(engine.io_stalled(), "Escape would stop nothing");
    engine
        .dispatch(Command::CancelIo { panel: None })
        .await
        .expect("cancel");
    let ended = tokio::time::timeout(Duration::from_secs(5), running)
        .await
        .expect("the call ends at once");
    match ended.expect("the call ran") {
        Ok(_) => "ok",
        Err(error) => error.code(),
    }
}

/// [`stopped`] for a command.
async fn stopped_command(engine: &Engine, command: Command) -> &'static str {
    let on = engine.clone();
    stopped(engine, async move { on.dispatch(command).await }).await
}

/// A server whose folders never answer; it counts who asked.
struct Mute {
    memory: MemoryFs,
    asked: Arc<AtomicUsize>,
}

#[async_trait]
impl Forward for Mute {
    fn inner(&self) -> &dyn Vfs {
        &self.memory
    }
    async fn list(&self, _dir: &Path) -> rc_vfs::Result<Vec<Entry>> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        std::future::pending().await
    }
}

/// Connection `id` is open and is a [`Mute`]; how often it was asked for a folder.
fn mute(engine: &Engine, id: i64) -> Arc<AtomicUsize> {
    let asked = Arc::new(AtomicUsize::new(0));
    let vfs: Arc<dyn Vfs> = Arc::new(Mute {
        memory: MemoryFs::new(),
        asked: Arc::clone(&asked),
    });
    engine
        .inner
        .remotes
        .open()
        .insert(BackendId::Ftp { connection_id: id }, vfs);
    asked
}

fn on_ftp(id: i64, path: &str) -> VfsPath {
    VfsPath {
        backend: BackendId::Ftp { connection_id: id },
        path: path.into(),
    }
}

#[tokio::test]
async fn escape_stops_the_connection_to_a_silent_ftp_server() {
    let (_root, engine) = engine_with_db(&[]).await;
    let (_server, port) = silent_server();
    let id = ftp_connection(&engine, port, None).await;
    let before = engine.panel_path(PanelId::Left);
    assert_eq!(stopped_command(&engine, change(id)).await, "cancelled");
    assert_eq!(engine.panel_path(PanelId::Left), before);
    assert!(!engine.io_stalled(), "nothing waits any more");
}

#[tokio::test]
async fn escape_stops_the_handshake_with_a_silent_ssh_server() {
    let bench = Bench::new().await;
    let (_server, port) = silent_server();
    let id = bench.connection("silent", port, None, true).await;
    assert_eq!(
        stopped_command(&bench.engine, change(id)).await,
        "cancelled"
    );
    assert_eq!(
        bench.engine.ssh_session(id),
        None,
        "no session is left half open"
    );
}

#[tokio::test]
async fn escape_stops_a_server_folder_that_does_not_list() {
    let (_root, engine) = engine(&[]).await;
    let asked = mute(&engine, 7);
    let before = engine.panel_path(PanelId::Left);
    let on = engine.clone();
    let shown = async move { on.show_path(PanelId::Left, on_ftp(7, "/srv")).await };
    assert_eq!(stopped(&engine, shown).await, "cancelled");
    assert_eq!(asked.load(Ordering::SeqCst), 1);
    assert_eq!(engine.panel_path(PanelId::Left), before);
}

/// Escape is the person's: a call of MCP waits on, and is none the window offers to stop.
#[tokio::test]
async fn a_wait_of_mcp_is_not_the_windows() {
    let (_root, engine) = engine(&[]).await;
    let asked = mute(&engine, 7);
    let on = engine.clone();
    let running = tokio::spawn(as_mcp(async move {
        on.show_path(PanelId::Left, on_ftp(7, "/srv")).await
    }));
    tokio::time::sleep(IO_STALL * 2).await;
    assert_eq!(asked.load(Ordering::SeqCst), 1, "it waits");
    assert!(!engine.io_stalled());
    assert_eq!(engine.inner.io_cancel.cancel(), 0);
    assert!(!running.is_finished());
    running.abort();
}

/// The folder last shown on the server is tried first; stopped there, the start folder is not.
#[tokio::test]
async fn a_stopped_drive_change_asks_no_other_folder() {
    let (_root, engine) = engine_with_db(&[]).await;
    let id = ftp_connection(&engine, 21, Some("/srv")).await;
    let asked = mute(&engine, id.0);
    engine.state().last_dirs[PanelId::Left.index()]
        .insert(format!("server:{id}"), on_ftp(id.0, "/deep/down"));
    let before = engine.panel_path(PanelId::Left);
    assert_eq!(stopped_command(&engine, change(id)).await, "cancelled");
    assert_eq!(asked.load(Ordering::SeqCst), 1);
    assert_eq!(engine.panel_path(PanelId::Left), before);
}

#[tokio::test]
async fn a_stopped_tab_asks_no_folder_above() {
    let (_root, engine) = engine(&[]).await;
    let asked = mute(&engine, 7);
    let on = engine.clone();
    let listed = async move {
        let folder = on_ftp(7, "/deep/down");
        on.list_nearest(&folder, SortOrder::default(), false).await
    };
    assert_eq!(stopped(&engine, listed).await, "cancelled");
    assert_eq!(asked.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn escape_stops_a_shell_on_a_silent_server() {
    let bench = Bench::new().await;
    let (_server, port) = silent_server();
    let id = bench.connection("silent", port, None, true).await;
    let open = Command::OpenSshTerminal {
        connection_id: id,
        panel: Some(PanelId::Left),
        cwd: None,
        size: None,
    };
    assert_eq!(stopped_command(&bench.engine, open).await, "cancelled");
    assert!(
        bench.engine.panel_terminals(PanelId::Left).is_empty(),
        "no terminal without a shell"
    );
}
