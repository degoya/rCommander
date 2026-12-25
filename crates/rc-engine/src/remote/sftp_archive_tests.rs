//! An archive on an SSH server whose session ends while the archive is held open (RC-130-79): the
//! next use opens the session and the archive again.

use std::{path::Path, sync::Arc};

use rc_vfs::{BackendId, VfsPath};
use tokio::io::AsyncReadExt as _;

use super::tests::{Harness, harness};
use crate::{Command, ConnectionId};

/// `tree.zip` in the server's home, and the root of the archive opened from there.
pub(crate) async fn archive_on(harness: &Harness, id: ConnectionId) -> VfsPath {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../rc-vfs/tests/fixtures/archives")
        .join("tree.zip");
    let home = harness.served.path().join("home/tester");
    std::fs::copy(fixture, home.join("tree.zip")).expect("the fixture");
    let file = VfsPath {
        backend: BackendId::sftp(id.0),
        path: "/home/tester/tree.zip".into(),
    };
    harness
        .engine
        .open_vfs(&file, true)
        .await
        .expect("connected");
    let root = harness.engine.archive_root(&file).await;
    root.expect("readable").expect("an archive")
}

async fn hello(harness: &Harness, root: &VfsPath) -> Vec<u8> {
    let vfs = harness
        .engine
        .open_vfs(root, true)
        .await
        .expect("the archive opens");
    let mut stream = vfs.open_read(Path::new("/hello.txt")).await.expect("open");
    let mut bytes = Vec::new();
    stream.read_to_end(&mut bytes).await.expect("read");
    bytes
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_archive_held_open_takes_the_new_session() {
    let harness = harness().await;
    let root = archive_on(&harness, harness.id).await;
    assert_eq!(hello(&harness, &root).await, b"hello archive\n");
    let first = harness.engine.archive_fs(&root.backend).expect("held");
    let again = harness.engine.archive_fs(&root.backend).expect("held");
    assert!(Arc::ptr_eq(&first, &again), "one session, one archive");

    harness
        .engine
        .dispatch(Command::DisconnectSession { id: harness.id })
        .await
        .expect("disconnected");
    assert_eq!(hello(&harness, &root).await, b"hello archive\n");
    let anew = harness.engine.archive_fs(&root.backend).expect("held");
    assert!(!Arc::ptr_eq(&first, &anew), "read through the new session");

    let outer = BackendId::sftp(harness.id.0);
    let ops = harness.engine.ops();
    assert!(ops.server_of(&outer).is_some());
    assert_eq!(
        ops.server_of(&root.backend),
        ops.server_of(&outer),
        "named after its server"
    );
}
