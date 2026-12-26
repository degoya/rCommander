//! RC-130-87: a copy within one SSH server is made by the server. The server of this process
//! (`support/servers.rs`) counts the contents that cross the line; what a copy looks like at its end
//! is what the stream makes of it. Lost connections are `server_copy_lost.rs`.

use std::{
    fs,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, SystemTime},
};

use rc_ops::{
    Backend, ConflictChoice, ErrorPolicy, JobChange, JobId, JobKind, JobOptions, JobSpec, JobState,
    Queue, ReadGuard, ReadGuards,
};
use rc_remote::sftp::SftpLimits;
use rc_vfs::{BackendId, VfsPath};

use crate::support::{Harness, payload, servers::Sftp};

const SFTP: BackendId = BackendId::sftp(1);
/// The same server over a second connection.
const OTHER: BackendId = BackendId::sftp(2);
/// Several pieces, and above the size from which a server copies itself (1 MiB).
const SIZE: usize = 5 << 20;

fn at(backend: &BackendId, path: &str) -> VfsPath {
    VfsPath {
        backend: backend.clone(),
        path: path.into(),
    }
}

fn options() -> JobOptions {
    JobOptions {
        on_error: ErrorPolicy::Skip,
        on_conflict: Some(ConflictChoice::Overwrite),
        ..JobOptions::default()
    }
}

fn copy(source: &str, target: &str) -> JobSpec {
    JobSpec {
        kind: JobKind::Copy {
            sources: vec![at(&SFTP, source)],
            target: at(&SFTP, target),
        },
        options: options(),
    }
}

fn moving(source: &str, target: &str) -> JobSpec {
    JobSpec {
        kind: JobKind::Move {
            sources: vec![at(&SFTP, source)],
            target: at(&SFTP, target),
        },
        options: options(),
    }
}

/// A server that copies its own files, with `/src/big.bin` and the empty folder `/out`.
async fn start() -> (Harness, Sftp) {
    let sftp = Sftp::copying(SftpLimits::default(), |_| {}).await;
    (serving(&sftp), sftp)
}

/// A queue on `sftp`, whose files are laid out.
fn serving(sftp: &Sftp) -> Harness {
    fs::create_dir_all(sftp.on_disk("/src")).expect("folder");
    fs::create_dir_all(sftp.on_disk("/out")).expect("folder");
    fs::write(sftp.on_disk("/src/big.bin"), payload(SIZE, 3)).expect("source");
    let harness = Harness::start();
    harness.queue.register(SFTP, Backend::new(sftp.vfs.clone()));
    harness
}

fn holds(sftp: &Sftp, path: &str, bytes: &[u8]) {
    let found = fs::read(sftp.on_disk(path)).expect("the file");
    assert!(found == bytes, "{path} is another file");
}

/// The names in the server's folder `dir`, sorted.
fn names(sftp: &Sftp, dir: &str) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(sftp.on_disk(dir))
        .expect("list")
        .map(|entry| {
            let name = entry.expect("entry").file_name();
            name.to_string_lossy().into_owned()
        })
        .collect();
    names.sort();
    names
}

/// Runs `act` once, at the first progress in the middle of the file.
fn midway(harness: &Harness, act: impl Fn(&Queue, JobId) + Send + 'static) {
    let done = AtomicBool::new(false);
    harness.on_event(move |queue, event| {
        if let JobChange::Progress { progress } = &event.change
            && progress.bytes_done > 0
            && progress.bytes_done < SIZE as u64
            && !done.swap(true, Ordering::SeqCst)
        {
            act(queue, event.job);
        }
    });
}

#[tokio::test]
async fn no_contents_cross_the_line_and_the_copy_is_as_a_stream_leaves_it() {
    let (harness, sftp) = start().await;
    let source = sftp.on_disk("/src/big.bin");
    let when = SystemTime::UNIX_EPOCH + Duration::from_secs(1_500_000_000);
    fs::File::options()
        .write(true)
        .open(&source)
        .and_then(|file| file.set_modified(when))
        .expect("an old time");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        fs::set_permissions(&source, fs::Permissions::from_mode(0o750)).expect("rights");
    }
    let done = harness.run(copy("/src/big.bin", "/out")).await;
    assert_eq!(done.state, JobState::Completed, "{done:?}");
    assert!(done.failures.is_empty(), "{:?}", done.failures);
    assert_eq!(done.progress.bytes_done, SIZE as u64);
    assert_eq!(sftp.faults.contents(), (0, 0), "read and written");
    holds(&sftp, "/out/big.bin", &payload(SIZE, 3));
    assert_eq!(names(&sftp, "/out"), ["big.bin"], "no temporary file");

    // The same copy streamed, as with the setting off.
    harness.queue.set_copy_on_server(false);
    fs::create_dir(sftp.on_disk("/streamed")).expect("folder");
    let done = harness.run(copy("/src/big.bin", "/streamed")).await;
    assert_eq!(done.state, JobState::Completed, "{done:?}");
    let (read, written) = sftp.faults.contents();
    assert!(read >= SIZE as u64, "{read} read");
    assert_eq!(written, SIZE as u64);
    let landed = |path: &str| {
        let meta = fs::metadata(sftp.on_disk(path)).expect("stat");
        (meta.modified().expect("time"), meta.permissions())
    };
    assert_eq!(landed("/out/big.bin"), landed("/streamed/big.bin"));
    assert_eq!(landed("/out/big.bin").0, when);
}

#[tokio::test]
async fn what_the_server_cannot_do_is_streamed_as_before() {
    let sftp = Sftp::copying(SftpLimits::default(), |serve| serve.copy_data = false).await;
    let harness = serving(&sftp);
    let done = harness.run(copy("/src/big.bin", "/out")).await;
    assert_eq!(done.state, JobState::Completed, "{done:?}");
    assert!(done.failures.is_empty(), "no message: {:?}", done.failures);
    assert_eq!(sftp.requests.count("extended copy-data"), 0, "not asked");
    holds(&sftp, "/out/big.bin", &payload(SIZE, 3));
}

#[tokio::test]
async fn a_checked_a_small_and_a_continued_file_are_streamed() {
    let (harness, sftp) = start().await;
    fs::write(sftp.on_disk("/src/small.bin"), payload(100_000, 1)).expect("small");
    let done = harness.run(copy("/src/small.bin", "/out")).await;
    assert_eq!(done.state, JobState::Completed, "{done:?}");

    let mut checked = copy("/src/big.bin", "/out");
    checked.options.verify = true;
    let done = harness.run(checked).await;
    assert_eq!(done.state, JobState::Completed, "{done:?}");

    fs::remove_file(sftp.on_disk("/out/big.bin")).expect("once more");
    let begun = &payload(SIZE, 3)[..SIZE / 2];
    fs::write(sftp.on_disk("/out/big.bin.rcpart"), begun).expect("a part");
    let mut continued = copy("/src/big.bin", "/out");
    continued.options.on_conflict = Some(ConflictChoice::Resume);
    let done = harness.run(continued).await;
    assert_eq!(done.state, JobState::Completed, "{done:?}");

    assert!(sftp.faults.pieces().is_empty());
    holds(&sftp, "/out/big.bin", &payload(SIZE, 3));
    holds(&sftp, "/out/small.bin", &payload(100_000, 1));
}

/// Two connections may reach two servers, or one as two users: such a copy is streamed.
#[tokio::test]
async fn between_two_connections_it_is_streamed() {
    let (harness, sftp) = start().await;
    let (again, _session) = sftp.again().await;
    harness.queue.register(OTHER, Backend::new(again));
    let mut spec = copy("/src/big.bin", "/out");
    spec.kind = JobKind::Copy {
        sources: vec![at(&SFTP, "/src/big.bin")],
        target: at(&OTHER, "/out"),
    };
    let done = harness.run(spec).await;
    assert_eq!(done.state, JobState::Completed, "{done:?}");
    assert!(sftp.faults.pieces().is_empty());
    holds(&sftp, "/out/big.bin", &payload(SIZE, 3));
}

#[tokio::test]
async fn the_progress_moves_while_the_server_copies() {
    let (harness, sftp) = start().await;
    sftp.faults.slow_copies(Duration::from_millis(120));
    let id = harness
        .queue
        .submit(copy("/src/big.bin", "/out"))
        .expect("accepted")
        .id;
    let done = harness.finish(id).await;
    assert_eq!(done.state, JobState::Completed, "{done:?}");
    let mut steps: Vec<u64> = harness
        .changes(id)
        .iter()
        .filter_map(|change| match change {
            JobChange::Progress { progress } => Some(progress.bytes_done),
            _ => None,
        })
        .collect();
    assert!(steps.is_sorted(), "{steps:?}");
    steps.dedup();
    assert!(steps.len() >= 3, "steps in between: {steps:?}");
    assert_eq!(steps.last(), Some(&(SIZE as u64)));
}

#[tokio::test]
async fn a_cancel_leaves_nothing_and_the_old_target_as_it_was() {
    let (harness, sftp) = start().await;
    fs::write(sftp.on_disk("/out/big.bin"), b"old").expect("target");
    sftp.faults.slow_copies(Duration::from_millis(120));
    midway(&harness, |queue, job| {
        queue.cancel(job).expect("cancel");
    });
    let done = harness.run(copy("/src/big.bin", "/out")).await;
    assert_eq!(done.state, JobState::Cancelled, "{done:?}");
    assert_eq!(names(&sftp, "/out"), ["big.bin"], "no temporary file");
    holds(&sftp, "/out/big.bin", b"old");
    holds(&sftp, "/src/big.bin", &payload(SIZE, 3));
}

#[tokio::test]
async fn a_pause_holds_the_server_and_it_goes_on_after_it() {
    let (harness, sftp) = start().await;
    sftp.faults.slow_copies(Duration::from_millis(120));
    midway(&harness, |queue, job| {
        queue.pause(job).expect("pause");
    });
    let id = harness
        .queue
        .submit(copy("/src/big.bin", "/out"))
        .expect("accepted")
        .id;
    for _ in 0..1000 {
        if harness.queue.job(id).expect("known").state == JobState::Paused {
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    // The piece at work comes to its end.
    tokio::time::sleep(Duration::from_millis(400)).await;
    let pieces = sftp.faults.pieces().len();
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert_eq!(
        harness.queue.job(id).expect("known").state,
        JobState::Paused
    );
    assert_eq!(sftp.faults.pieces().len(), pieces, "nothing is asked for");
    harness.queue.resume(id).expect("resume");
    let done = harness.finish(id).await;
    assert_eq!(done.state, JobState::Completed, "{done:?}");
    holds(&sftp, "/out/big.bin", &payload(SIZE, 3));
    assert_eq!(sftp.faults.contents(), (0, 0));
}

/// Refused in the middle, the file is streamed from its start; the next one is tried again. A server
/// that refuses the very first piece is not asked again by the job.
#[tokio::test]
async fn a_refusal_falls_back_to_the_stream() {
    for (after, asked_for_the_second) in [(1, true), (0, false)] {
        let (harness, sftp) = start().await;
        fs::write(sftp.on_disk("/src/second.bin"), payload(SIZE, 9)).expect("second");
        sftp.faults.refuse_copy_after(after);
        let done = harness.run(copy("/src", "/out")).await;
        assert_eq!(done.state, JobState::Completed, "{done:?}");
        assert!(done.failures.is_empty(), "{:?}", done.failures);
        assert_eq!(done.progress.bytes_done, 2 * SIZE as u64, "counted once");
        holds(&sftp, "/out/src/big.bin", &payload(SIZE, 3));
        holds(&sftp, "/out/src/second.bin", &payload(SIZE, 9));
        assert_eq!(names(&sftp, "/out/src"), ["big.bin", "second.bin"]);
        let streamed = if asked_for_the_second { 1 } else { 2 };
        let (read, written) = sftp.faults.contents();
        assert_eq!(read / SIZE as u64, streamed, "{read} read");
        assert_eq!(written, streamed * SIZE as u64);
    }
}

/// A target that is its source under another name keeps its contents, whichever way that comes about.
#[cfg(unix)]
#[tokio::test]
async fn a_source_that_is_its_target_stays_whole() {
    let (harness, sftp) = start().await;
    let source = sftp.on_disk("/src/big.bin");
    std::os::unix::fs::symlink(sftp.on_disk("/src"), sftp.on_disk("/linked")).expect("link");
    fs::hard_link(&source, sftp.on_disk("/out/big.bin")).expect("hard link");
    for target in ["/linked", "/out"] {
        let done = harness.run(copy("/src/big.bin", target)).await;
        assert!(done.state.is_finished(), "{done:?}");
        holds(&sftp, "/src/big.bin", &payload(SIZE, 3));
        holds(&sftp, "/out/big.bin", &payload(SIZE, 3));
    }
    // A link to the source under the target's name is replaced, not written through.
    fs::remove_file(sftp.on_disk("/out/big.bin")).expect("removed");
    std::os::unix::fs::symlink(&source, sftp.on_disk("/out/big.bin")).expect("link");
    let done = harness.run(copy("/src/big.bin", "/out")).await;
    assert!(done.state.is_finished(), "{done:?}");
    holds(&sftp, "/src/big.bin", &payload(SIZE, 3));
    assert_eq!(names(&sftp, "/src"), ["big.bin"]);
}

/// On one file system a move is a rename; onto another the server copies, and the source goes after
/// the copy has its name.
#[tokio::test]
async fn a_move_onto_another_file_system_copies_and_then_removes() {
    let sftp = Sftp::copying(SftpLimits::default(), |serve| {
        serve.mounted = Some("/disk".to_owned());
    })
    .await;
    let harness = serving(&sftp);
    fs::create_dir(sftp.on_disk("/disk")).expect("mount");
    let done = harness.run(moving("/src/big.bin", "/disk")).await;
    assert_eq!(done.state, JobState::Completed, "{done:?}");
    assert!(done.failures.is_empty(), "{:?}", done.failures);
    holds(&sftp, "/disk/big.bin", &payload(SIZE, 3));
    assert!(!sftp.on_disk("/src/big.bin").exists());
    assert_eq!(sftp.faults.contents(), (0, 0));
    let asked = sftp.requests.all();
    let place = |line: &str| asked.iter().rposition(|request| request == line);
    let gone = place("remove /src/big.bin").expect("the source is removed");
    let last = place("extended copy-data").expect("the server copied");
    assert!(last < gone, "{asked:?}");
}

/// Its copy cancelled, a move keeps its source.
#[tokio::test]
async fn a_move_cancelled_in_the_middle_keeps_its_source() {
    let sftp = Sftp::copying(SftpLimits::default(), |serve| {
        serve.mounted = Some("/disk".to_owned());
    })
    .await;
    let harness = serving(&sftp);
    fs::create_dir(sftp.on_disk("/disk")).expect("mount");
    sftp.faults.slow_copies(Duration::from_millis(120));
    midway(&harness, |queue, job| {
        queue.cancel(job).expect("cancel");
    });
    let done = harness.run(moving("/src/big.bin", "/disk")).await;
    assert_eq!(done.state, JobState::Cancelled, "{done:?}");
    holds(&sftp, "/src/big.bin", &payload(SIZE, 3));
    assert_eq!(names(&sftp, "/disk"), Vec::<String>::new());
}

/// A limit that would hold a stream for minutes: nothing crosses the line, so nothing waits.
#[tokio::test]
async fn the_speed_limit_does_not_slow_the_server() {
    let (harness, sftp) = start().await;
    harness.queue.set_speed_limit(rc_ops::MIN_SPEED_LIMIT);
    let done = harness.run(copy("/src/big.bin", "/out")).await;
    assert_eq!(done.state, JobState::Completed, "{done:?}");
    holds(&sftp, "/out/big.bin", &payload(SIZE, 3));
}

/// Applies always and refuses files named `id_rsa`.
struct NoKeys;

impl ReadGuards for NoKeys {
    fn applies(&self) -> bool {
        true
    }

    fn guard(&self, _backend: &BackendId) -> ReadGuard {
        Arc::new(|path: &Path| (path.file_name()? == "id_rsa").then_some("a key"))
    }
}

/// A job of an MCP call takes the same way through the same guards: what it may not read, the server
/// is not told to copy either.
#[tokio::test]
async fn a_guarded_job_does_not_copy_what_it_may_not_read() {
    let (harness, sftp) = start().await;
    fs::write(sftp.on_disk("/src/id_rsa"), payload(SIZE, 8)).expect("a key");
    harness.queue.set_read_guards(Arc::new(NoKeys));
    let done = harness.run(copy("/src", "/out")).await;
    let codes: Vec<&str> = done
        .failures
        .iter()
        .map(|failure| failure.code.as_str())
        .collect();
    assert_eq!(codes, ["sensitive_path"]);
    assert_eq!(names(&sftp, "/out/src"), ["big.bin"]);
    assert_eq!(sftp.requests.count("open /src/id_rsa"), 0);
    assert_eq!(sftp.requests.count("open /src/big.bin"), 1);
    assert_eq!(sftp.faults.contents(), (0, 0), "the other by the server");
}
