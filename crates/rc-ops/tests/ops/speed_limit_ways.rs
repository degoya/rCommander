//! Which transfers the speed limit counts (RC-130-83): every way the queue's bytes take to and
//! from a server, each found by the time it takes.

use rc_ops::{ExtractSettings, JobKind, JobOptions, JobSpec, JobState, PackSettings, Queue};
use rc_vfs::{BackendId, MemoryFs, VfsPath};
use tokio::time::Instant;

use crate::support::{Harness, mem, payload, read, write};

const KIB: u64 = 1024;
const SIZE: usize = 512 * 1024;
const SFTP: BackendId = BackendId::sftp(1);
const FTP: BackendId = BackendId::Ftp { connection_id: 2 };

/// A connection of a plugin, as object storage is one.
fn store() -> BackendId {
    BackendId::Plugin {
        plugin: "store".into(),
        connection_id: Some(3),
    }
}

/// The one tree of a plugin without a connection.
fn tree() -> BackendId {
    BackendId::Plugin {
        plugin: "tree".into(),
        connection_id: None,
    }
}

fn at(backend: &BackendId, path: &str) -> VfsPath {
    VfsPath {
        backend: backend.clone(),
        path: path.into(),
    }
}

async fn took(queue: &Queue, kind: JobKind, options: JobOptions) -> f64 {
    let started = Instant::now();
    let id = queue
        .submit(JobSpec { kind, options })
        .expect("accepted")
        .id;
    let done = queue.wait(id).await.expect("known");
    assert_eq!(done.state, JobState::Completed, "{done:?}");
    started.elapsed().as_secs_f64()
}

/// Seconds a copy of [`SIZE`] bytes from `source` to `target` takes at 128 KiB a second.
async fn copied(source: &BackendId, target: &BackendId, options: JobOptions) -> f64 {
    let harness = Harness::start();
    let from = harness.memory_as(source.clone());
    let to = harness.memory_as(target.clone());
    let data = payload(SIZE, 3);
    write(&from, "/d/a.bin", &data).await;
    harness.queue.set_speed_limit(128 * KIB);
    let kind = JobKind::Copy {
        sources: vec![at(source, "/d/a.bin")],
        target: at(target, "/t"),
    };
    let took = took(&harness.queue, kind, options).await;
    assert!(read(&to, "/t/a.bin").await == data);
    took
}

fn about(took: f64, seconds: f64) -> bool {
    (seconds * 0.93..=seconds * 1.06).contains(&took)
}

#[tokio::test(start_paused = true)]
async fn every_kind_of_server_counts_in_both_directions() {
    let here = BackendId::Memory(1);
    for server in [SFTP, FTP, store()] {
        let up = copied(&here, &server, JobOptions::default()).await;
        assert!(about(up, 4.0), "up to {server:?}: {up}");
        let down = copied(&server, &here, JobOptions::default()).await;
        assert!(about(down, 4.0), "down from {server:?}: {down}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_copy_from_server_to_server_counts_once() {
    for (one, two) in [(SFTP, FTP), (store(), SFTP), (SFTP, BackendId::sftp(9))] {
        let across = copied(&one, &two, JobOptions::default()).await;
        assert!(about(across, 4.0), "{one:?} to {two:?}: {across}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_plugins_tree_without_a_connection_does_not_count() {
    let here = BackendId::Memory(1);
    for (from, to) in [(tree(), here.clone()), (here, tree())] {
        let took = copied(&from, &to, JobOptions::default()).await;
        assert!(took < 0.1, "{from:?} to {to:?}: {took}");
    }
}

/// A verified upload is read back from the server: those bytes count as well.
#[tokio::test(start_paused = true)]
async fn what_a_check_reads_back_counts() {
    let options = JobOptions {
        verify: true,
        ..JobOptions::default()
    };
    let took = copied(&BackendId::Memory(1), &SFTP, options).await;
    assert!(about(took, 8.0), "{took}");
}

#[tokio::test(start_paused = true)]
async fn a_checksum_of_a_servers_file_counts_what_it_reads() {
    let harness = Harness::start();
    let server = harness.memory_as(SFTP);
    write(&server, "/d/a.bin", &payload(SIZE, 3)).await;
    harness.queue.set_speed_limit(128 * KIB);
    let kind = JobKind::ChecksumCreate {
        dir: at(&SFTP, "/d"),
        names: vec!["a.bin".into()],
        algorithm: rc_checksum::Algorithm::Sha256,
        layout: rc_checksum::Layout::PerFile,
    };
    let took = took(&harness.queue, kind, JobOptions::default()).await;
    assert!(about(took, 4.0), "{took}");
}

/// Packing and unpacking work off the async threads, where the paused clock stands still: these
/// two run on the real one, a quarter of a second at the least and with no upper bound to miss.
#[tokio::test]
async fn packing_from_a_server_and_unpacking_from_one_and_onto_one_count() {
    const BYTES: usize = 128 * 1024;
    const LEAST: f64 = 0.25;
    let root = tempfile::tempdir().expect("temp dir");
    let harness = Harness::start();
    harness.local();
    let server: MemoryFs = harness.memory_as(SFTP);
    let data = payload(BYTES, 9);
    write(&server, "/d/a.bin", &data).await;
    let archive = root.path().join("a.zip");
    let options = JobOptions::default;
    let queue = &harness.queue;

    queue.set_speed_limit(256 * KIB);
    let pack = JobKind::Pack {
        sources: vec![at(&SFTP, "/d/a.bin")],
        target: VfsPath::local(&archive),
        settings: PackSettings {
            level: 0,
            ..PackSettings::default()
        },
        there: Default::default(),
    };
    let packed = took(queue, pack, options()).await;
    assert!(packed >= LEAST, "packing: {packed}");

    let zip = std::fs::read(&archive).expect("the archive");
    assert!(zip.len() >= BYTES, "stored");
    write(&server, "/d/a.zip", &zip).await;
    let unpack = |archive: VfsPath, target: VfsPath| JobKind::Extract {
        archives: vec![archive],
        target,
        settings: ExtractSettings::default(),
    };
    let here = harness.memory(1);
    let down = unpack(at(&SFTP, "/d/a.zip"), mem(1, "/down"));
    let down = took(queue, down, options()).await;
    assert!(down >= LEAST, "unpacking from the server: {down}");
    assert!(read(&here, "/down/a.bin").await == data);

    let up = unpack(VfsPath::local(&archive), at(&SFTP, "/up"));
    let up = took(queue, up, options()).await;
    assert!(up >= LEAST, "unpacking onto the server: {up}");
    assert!(read(&server, "/up/a.bin").await == data);
}
