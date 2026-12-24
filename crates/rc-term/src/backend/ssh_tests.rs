//! The SSH back end against the in-process shell server of `rc-remote`'s testkit: the PTY
//! request, `window-change`, the exit status, a channel or connection that ends without one, and
//! the end the terminal asks for, also of a program that reads nothing ([`deaf_server`]).

use std::{
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

use rc_remote::{
    SshSession,
    ssh::{SessionOptions, SshTarget, start_pty_shell},
    testkit::{MemoryCredentials, MemoryGate, PASSWORD, PtyRequest, ShellServer, host_key_a},
};
use russh::{
    Channel, ChannelId,
    server::{self, Auth, ChannelOpenHandle, Msg, Session},
};
use tokio::net::TcpListener;
use tokio_util::sync::CancellationToken;

use super::spawn_ssh;
use crate::{SessionOptions as TermOptions, TermError, TermId, TermSession, TermSize};

/// A logged-in session on `server`.
async fn connect(server: &ShellServer) -> SshSession {
    connect_to(server.port).await
}

/// A logged-in session on the server at `port` of this computer.
async fn connect_to(port: u16) -> SshSession {
    let target = SshTarget {
        host: "127.0.0.1".to_owned(),
        port,
        user: "tester".to_owned(),
    };
    let credentials = MemoryCredentials {
        password: Some(PASSWORD.to_owned()),
        ..MemoryCredentials::default()
    };
    SshSession::connect(
        &target,
        &SessionOptions::default(),
        Arc::new(MemoryGate::trusting(&host_key_a())),
        &credentials,
        &CancellationToken::new(),
    )
    .await
    .expect("connected")
}

/// A terminal session of `size` on a new shell channel of `ssh`; `keep` lives with the channel.
async fn open(ssh: &SshSession, size: TermSize, keep: Arc<()>) -> TermSession {
    let mut channel = ssh.open_channel().await.expect("a channel");
    start_pty_shell(
        &mut channel,
        "xterm-256color",
        u32::from(size.cols),
        u32::from(size.rows),
    )
    .await
    .expect("a PTY and a shell");
    TermSession::start(
        TermId::next(),
        spawn_ssh(channel, keep),
        TermOptions {
            title: "box".into(),
            shell: "ssh".into(),
            cwd: PathBuf::from("~"),
            size,
            scrollback: 100,
        },
    )
}

/// Waits until the screen shows `needle`.
async fn shows(session: &TermSession, needle: &str) {
    let started = Instant::now();
    loop {
        let screen = session.screen(100);
        let text = [screen.scrollback, screen.lines].concat().join("\n");
        if text.contains(needle) {
            return;
        }
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "{needle:?} never showed:\n{text}"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// Waits until `check` holds.
async fn eventually(what: &str, check: impl Fn() -> bool) {
    let started = Instant::now();
    while !check() {
        assert!(started.elapsed() < Duration::from_secs(5), "never: {what}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

async fn ends(session: &TermSession) -> Option<u32> {
    tokio::time::timeout(Duration::from_secs(5), session.wait_exit())
        .await
        .expect("the shell ends")
}

#[tokio::test]
async fn the_shell_gets_its_pty_its_new_size_and_reports_its_exit_status() {
    let server = ShellServer::start(host_key_a()).await;
    let ssh = connect(&server).await;
    let keep = Arc::new(());
    let session = open(
        &ssh,
        TermSize {
            rows: 30,
            cols: 100,
        },
        Arc::clone(&keep),
    )
    .await;
    shows(&session, "tester@test:~$").await;
    assert_eq!(
        server.ptys(),
        vec![PtyRequest {
            term: "xterm-256color".to_owned(),
            cols: 100,
            rows: 30,
        }]
    );

    session
        .resize(TermSize {
            rows: 40,
            cols: 120,
        })
        .expect("resized");
    eventually("the server saw the new size", || {
        server.resizes() == vec![(120, 40)]
    })
    .await;

    session.write(b"whoami\r".to_vec()).expect("typed");
    shows(&session, "\ntester\n").await;
    session.write(b"exit 3\r".to_vec()).expect("typed");
    assert_eq!(ends(&session).await, Some(3));
    assert_eq!(
        Arc::strong_count(&keep),
        1,
        "the channel let go of its lease"
    );
    assert!(matches!(
        session.write(b"x".to_vec()),
        Err(TermError::Exited)
    ));
    assert_eq!(server.lines(), ["whoami", "exit 3"]);
}

#[tokio::test]
async fn a_channel_closed_without_a_status_ends_without_a_code() {
    let server = ShellServer::start(host_key_a()).await;
    let ssh = connect(&server).await;
    let session = open(&ssh, TermSize::default(), Arc::new(())).await;
    shows(&session, "$").await;
    session.write(b"hangup\r".to_vec()).expect("typed");
    assert_eq!(ends(&session).await, None);
}

#[tokio::test]
async fn a_connection_that_ends_ends_the_terminal() {
    let server = ShellServer::start(host_key_a()).await;
    let ssh = connect(&server).await;
    let session = open(&ssh, TermSize::default(), Arc::new(())).await;
    shows(&session, "$").await;
    session.write(b"drop\r".to_vec()).expect("typed");
    assert_eq!(ends(&session).await, None);
    eventually("the connection is gone", || ssh.is_closed()).await;
}

#[tokio::test]
async fn shutdown_closes_the_channel_and_keeps_the_connection() {
    let server = ShellServer::start(host_key_a()).await;
    let ssh = connect(&server).await;
    let keep = Arc::new(());
    let session = open(&ssh, TermSize::default(), Arc::clone(&keep)).await;
    shows(&session, "$").await;
    session.shutdown();
    assert_eq!(ends(&session).await, None);
    assert_eq!(Arc::strong_count(&keep), 1);
    assert!(!ssh.is_closed(), "only the channel ended");
    let again = open(&ssh, TermSize::default(), Arc::new(())).await;
    shows(&again, "$").await;
    assert_eq!(server.accepts(), 1, "both terminals on one TCP connection");
}

/// A connection whose programs read nothing: its channels are kept and never read, so their
/// window is not given back.
#[derive(Default)]
struct Deaf {
    kept: Vec<Channel<Msg>>,
}

impl server::Handler for Deaf {
    type Error = russh::Error;

    async fn auth_password(&mut self, _user: &str, _password: &str) -> Result<Auth, Self::Error> {
        Ok(Auth::Accept)
    }

    async fn channel_open_session(
        &mut self,
        channel: Channel<Msg>,
        reply: ChannelOpenHandle,
        _session: &mut Session,
    ) -> Result<(), Self::Error> {
        self.kept.push(channel);
        reply.accept().await;
        Ok(())
    }

    async fn pty_request(
        &mut self,
        channel: ChannelId,
        _term: &str,
        _cols: u32,
        _rows: u32,
        _pix_width: u32,
        _pix_height: u32,
        _modes: &[(russh::Pty, u32)],
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        session.channel_success(channel)
    }

    async fn shell_request(
        &mut self,
        channel: ChannelId,
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        session.channel_success(channel)
    }
}

/// The port of a server that takes one connection ([`Deaf`]) and 4 KiB per channel.
async fn deaf_server() -> u16 {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.expect("bind");
    let port = listener.local_addr().expect("address").port();
    let mut config = server::Config::default();
    config.keys = vec![host_key_a()];
    config.window_size = 4096;
    tokio::spawn(async move {
        let (stream, _) = listener.accept().await.expect("a connection");
        let running = server::run_stream(Arc::new(config), stream, Deaf::default())
            .await
            .expect("served");
        let _ = running.await;
    });
    port
}

/// RC-130-44: the end comes although the program takes none of what was typed, and the
/// connection is free again.
#[tokio::test]
async fn shutdown_ends_a_terminal_whose_program_reads_nothing() {
    let port = deaf_server().await;
    let ssh = connect_to(port).await;
    let keep = Arc::new(());
    let session = open(&ssh, TermSize::default(), Arc::clone(&keep)).await;
    session.write(vec![b'x'; 64 * 1024]).expect("queued");
    session.shutdown();
    // The writer's grace, the reader's, and room for a slow machine.
    let ended = tokio::time::timeout(Duration::from_secs(15), session.wait_exit()).await;
    assert_eq!(ended.expect("the terminal ends"), None);
    assert_eq!(
        Arc::strong_count(&keep),
        1,
        "the channel let go of its lease"
    );
    assert!(!ssh.is_closed(), "only the channel ended");
}

#[test]
fn a_full_input_queue_refuses_a_write_rather_than_grow() {
    use crate::{INPUT_QUEUE, TermBackend};
    // A writer that never takes anything: a server that stopped reading.
    let (input, _queued) = tokio::sync::mpsc::channel(INPUT_QUEUE);
    let (close, _) = tokio::sync::watch::channel(false);
    let backend = super::SshBackend {
        input,
        close,
        ended: Arc::new(std::sync::atomic::AtomicBool::new(false)),
    };
    for _ in 0..INPUT_QUEUE {
        backend.write(b"x".to_vec()).expect("room");
    }
    assert!(matches!(
        backend.write(b"x".to_vec()),
        Err(TermError::InputFull)
    ));
    // The end does not need room in the queue.
    backend.shutdown();
    assert!(*backend.close.borrow());
    assert!(matches!(
        backend.write(b"x".to_vec()),
        Err(TermError::Exited)
    ));
}
