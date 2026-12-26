//! A log on an FTP server followed through the engine (RC-130-86): the steps stay on the login
//! the panel made, none of them makes one of its own once the person has disconnected, and they
//! go on when the server is open again.

use std::{fs, io::Write as _, path::Path};

use rc_remote::ftp::test_server::{Options, TestServer};
use rc_vfs::VfsPath;

use super::panel_tests::{add_ftp, open_in};
use super::*;
use crate::{
    Command, PanelId,
    remote::sftp::tests::harness,
    viewer::{Followed, Follower, Trouble},
};

fn append(path: &Path, line: &str) {
    fs::OpenOptions::new()
        .append(true)
        .open(path)
        .expect("open")
        .write_all(line.as_bytes())
        .expect("append");
}

async fn step(engine: &Engine, path: &VfsPath, follower: &Follower) -> Follower {
    let vfs = engine.vfs_to_follow(path).expect("open");
    match follower.step(vfs).await.expect("step") {
        Followed::Grown(next) => next,
        other => panic!("not grown: {other:?}"),
    }
}

#[tokio::test]
async fn following_a_log_never_logs_in() {
    let base = harness().await;
    let engine = &base.engine;
    let server = TestServer::start(Options::default()).await;
    let log = server.local("app.txt");
    fs::write(&log, "line\n".repeat(1000)).expect("log");
    let id = add_ftp(engine, &server, ConnectionKind::Ftp, "files").await;
    open_in(engine, PanelId::Right, id)
        .await
        .expect("FTP opens");
    let path = VfsPath {
        backend: backend(id),
        path: "/app.txt".into(),
    };
    let vfs = engine.vfs_to_follow(&path).expect("open");
    let mut follower = Follower::open(vfs, path.path.clone())
        .await
        .expect("follows");
    for _ in 0..5 {
        append(&log, "one more\n");
        follower = step(engine, &path, &follower).await;
    }
    assert_eq!(follower.window().size(), 5000 + 5 * 9);
    assert_eq!(server.passwords_received(), 1, "the panel's login alone");

    engine
        .dispatch(Command::DisconnectSession { id })
        .await
        .expect("disconnected");
    append(&log, "unseen\n");
    let refused = engine.vfs_to_follow(&path).err().expect("closed");
    assert_eq!(Trouble::of(&refused), Trouble::Lost);
    assert_eq!(server.passwords_received(), 1, "following logs in nowhere");

    open_in(engine, PanelId::Right, id)
        .await
        .expect("FTP opens again");
    let follower = step(engine, &path, &follower).await;
    assert_eq!(follower.window().size(), 5000 + 5 * 9 + 7);
    assert_eq!(server.passwords_received(), 2, "the person's second login");
}
