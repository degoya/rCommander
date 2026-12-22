//! What a file costs on a server (RC-120-27), counted by the in-process SFTP server: an upload
//! gives its file time and rights in one `SETSTAT` without a look first, and unpacking looks at
//! each target once; whether a moved file is its own target is asked once per folder, and only
//! where a move replaces something (RC-120-87).

use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, SystemTime},
};

use crate::support::{Harness, servers::Sftp};
use rc_ops::{
    Backend, ConflictChoice, ErrorPolicy, ExtractSettings, JobKind, JobOptions, JobSnapshot,
    JobSpec, JobState,
};
use rc_vfs::{BackendId, Vfs, VfsPath};

const SERVER: BackendId = BackendId::sftp(1);

/// A server registered with the queue as [`SERVER`], beside this machine.
async fn server(harness: &Harness) -> Sftp {
    harness.local();
    let sftp = Sftp::start().await;
    let vfs = Arc::clone(&sftp.vfs) as Arc<dyn Vfs>;
    harness.queue.register(SERVER, Backend::new(vfs));
    sftp
}

fn on_server(path: &str) -> VfsPath {
    VfsPath {
        backend: SERVER,
        path: PathBuf::from(path),
    }
}

fn stopping() -> JobOptions {
    JobOptions {
        on_error: ErrorPolicy::Cancel,
        ..JobOptions::default()
    }
}

fn completed(done: &JobSnapshot) {
    assert_eq!(done.state, JobState::Completed, "{:?}", done.failures);
    assert!(done.failures.is_empty(), "{:?}", done.failures);
}

#[tokio::test]
async fn an_uploaded_file_gets_its_time_and_rights_in_one_setstat() {
    let harness = Harness::start();
    let sftp = server(&harness).await;
    let here = tempfile::tempdir().expect("local");
    let source = here.path().join("a.txt");
    fs::write(&source, b"small").expect("file");
    let when = SystemTime::UNIX_EPOCH + Duration::from_secs(1_600_000_000);
    fs::File::options()
        .write(true)
        .open(&source)
        .and_then(|file| file.set_modified(when))
        .expect("mtime");

    sftp.requests.clear();
    let done = harness
        .run(JobSpec {
            kind: JobKind::Copy {
                sources: vec![VfsPath::local(&source)],
                target: on_server("/"),
            },
            options: stopping(),
        })
        .await;
    completed(&done);
    let asked = sftp.requests.all();
    assert_eq!(sftp.requests.count("setstat /a.txt"), 1, "{asked:?}");
    assert_eq!(
        sftp.requests.count("stat /a.txt"),
        0,
        "no look first: {asked:?}"
    );
    let copied = fs::metadata(sftp.on_disk("/a.txt")).expect("copied");
    assert_eq!(copied.modified().expect("mtime"), when, "the time kept");
}

#[tokio::test]
async fn unpacking_onto_a_server_looks_at_each_target_once() {
    let harness = Harness::start();
    let sftp = server(&harness).await;
    let archive = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../rc-vfs/tests/fixtures/archives")
        .join("tree.tar.gz");

    sftp.requests.clear();
    let done = harness
        .run(JobSpec {
            kind: JobKind::Extract {
                archives: vec![VfsPath::local(archive)],
                target: on_server("/out"),
                settings: ExtractSettings::default(),
            },
            options: stopping(),
        })
        .await;
    completed(&done);
    let looks: Vec<String> = sftp
        .requests
        .all()
        .into_iter()
        .filter(|line| line.starts_with("stat ") || line.starts_with("lstat "))
        .filter(|line| line.ends_with("/hello.txt"))
        .collect();
    // One look before the write - the link check's, which serves the conflict check - and one
    // when the finished part is renamed onto the target without replacing it
    // (`rc_vfs::Vfs::rename_no_replace` looks first where the server cannot refuse).
    assert_eq!(
        looks.len(),
        2,
        "the link check's look serves the conflict check: {looks:?}"
    );
}

/// RC-120-87: two files that replace two others in one folder ask once whether the folders are
/// one - an empty file made, looked for on this machine and removed; a copy asks nothing.
#[tokio::test]
async fn a_move_asks_about_its_folder_once_and_a_copy_never() {
    let harness = Harness::start();
    let sftp = server(&harness).await;
    let here = tempfile::tempdir().expect("local");
    let names = ["a.txt", "b.txt"];
    fs::create_dir(sftp.on_disk("/up")).expect("mkdir");
    for name in names {
        fs::write(here.path().join(name), b"new").expect("file");
        fs::write(sftp.on_disk("/up").join(name), b"old").expect("file");
    }
    let sources = || {
        names
            .iter()
            .map(|name| VfsPath::local(here.path().join(name)))
            .collect::<Vec<_>>()
    };
    let copying = JobKind::Copy {
        sources: sources(),
        target: on_server("/up"),
    };
    let moving = JobKind::Move {
        sources: sources(),
        target: on_server("/up"),
    };
    for (kind, asked) in [(copying, 0), (moving, 1)] {
        sftp.requests.clear();
        let options = JobOptions {
            on_conflict: Some(ConflictChoice::Overwrite),
            ..stopping()
        };
        completed(&harness.run(JobSpec { kind, options }).await);
        let requests = sftp.requests.all();
        for request in ["open /up/rc-", "remove /up/rc-"] {
            let count = requests
                .iter()
                .filter(|line| line.starts_with(request))
                .count();
            assert_eq!(count, asked, "{request}: {requests:?}");
        }
    }
}
