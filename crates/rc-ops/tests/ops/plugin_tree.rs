//! Files onto, out of and within a plugin's tree (RC-120-41): through a part file where the tree
//! renames, continued where it appends too, under its own name where a write is whole - and never
//! over a file nobody decided about. Who may be asked goes by who submitted the job.

use std::{
    io,
    path::{Path, PathBuf},
    pin::Pin,
    sync::{Arc, Mutex},
    task::{Context, Poll},
};

use async_trait::async_trait;
use rc_ops::{
    Backend, ConflictChoice, ErrorPolicy, JobChange, JobKind, JobOptions, JobSpec, JobState,
    ReadGuard, ReadGuards, Written,
};
use rc_vfs::{
    BackendId, Capabilities, MemoryFs, TreeFeatures, Vfs, VfsError, VfsPath, WriteMode, WriteStream,
};
use tokio::io::{AsyncWrite, AsyncWriteExt as _};

use crate::support::{Harness, exists, mem, payload, read, write};

const SIZE: usize = 64 * 1024;

/// What a tree was called for.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Call {
    Write(PathBuf, WriteMode, Option<u64>),
    Rename(PathBuf, PathBuf),
}

type Calls = Arc<Mutex<Vec<Call>>>;

/// A plugin's tree over memory: it does what `features` name and nothing else.
struct Tree {
    fs: MemoryFs,
    features: TreeFeatures,
    calls: Calls,
    /// A file somebody else puts under the target's name as it is being written.
    late: Option<Vec<u8>>,
    /// Whether this is the variant that asks, and the one a job is given for the window.
    asks: bool,
    asked: Arc<Mutex<Vec<bool>>>,
}

impl Tree {
    fn new(features: TreeFeatures) -> Self {
        Self {
            fs: MemoryFs::new(),
            features,
            calls: Arc::default(),
            late: None,
            asks: false,
            asked: Arc::default(),
        }
    }

    fn log(&self, call: Call) {
        self.calls.lock().expect("calls").push(call);
    }
}

fn unsupported(path: &Path) -> VfsError {
    VfsError::Unsupported {
        path: path.to_path_buf(),
        operation: "a feature the tree does not name",
    }
}

#[async_trait]
impl rc_vfs::testing::Forward for Tree {
    fn inner(&self) -> &dyn Vfs {
        &self.fs
    }
    fn capabilities(&self) -> Capabilities {
        Capabilities {
            rename_across_dirs: self.features.rename,
            ..self.fs.capabilities()
        }
    }
    fn tree_features(&self) -> Option<TreeFeatures> {
        Some(self.features)
    }
    fn attended(&self) -> Option<Arc<dyn Vfs>> {
        (!self.asks).then(|| {
            Arc::new(Self {
                fs: self.fs.clone(),
                features: self.features,
                calls: Arc::clone(&self.calls),
                late: self.late.clone(),
                asks: true,
                asked: Arc::clone(&self.asked),
            }) as Arc<dyn Vfs>
        })
    }
    async fn open_read_at(&self, path: &Path, offset: u64) -> rc_vfs::Result<rc_vfs::ReadStream> {
        self.fs.open_read_at(path, offset).await
    }
    async fn open_write(&self, path: &Path, mode: WriteMode) -> rc_vfs::Result<WriteStream> {
        self.log(Call::Write(path.to_path_buf(), mode, None));
        self.fs.open_write(path, mode).await
    }
    async fn open_write_sized(
        &self,
        path: &Path,
        mode: WriteMode,
        size: u64,
    ) -> rc_vfs::Result<WriteStream> {
        self.log(Call::Write(path.to_path_buf(), mode, Some(size)));
        self.asked.lock().expect("asked").push(self.asks);
        if mode == WriteMode::Append && !self.features.append {
            return Err(unsupported(path));
        }
        if !self.features.whole_writes {
            return self.fs.open_write(path, mode).await;
        }
        Ok(Box::new(Whole {
            fs: self.fs.clone(),
            path: path.to_path_buf(),
            mode,
            late: self.late.clone(),
            bytes: Vec::new(),
            ending: None,
        }))
    }
    async fn rename(&self, from: &Path, to: &Path) -> rc_vfs::Result<()> {
        self.log(Call::Rename(from.to_path_buf(), to.to_path_buf()));
        let folder = self.fs.stat(from).await?.is_dir_like();
        if !self.features.rename || (folder && !self.features.rename_folders) {
            return Err(unsupported(from));
        }
        self.fs.rename(from, to).await
    }
}

type Ending = Pin<Box<dyn Future<Output = io::Result<()>> + Send>>;

/// A write that shows nothing until it is shut down.
struct Whole {
    fs: MemoryFs,
    path: PathBuf,
    mode: WriteMode,
    late: Option<Vec<u8>>,
    bytes: Vec<u8>,
    ending: Option<Ending>,
}

impl AsyncWrite for Whole {
    fn poll_write(
        mut self: Pin<&mut Self>,
        _: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<io::Result<usize>> {
        self.bytes.extend_from_slice(bytes);
        Poll::Ready(Ok(bytes.len()))
    }

    fn poll_flush(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        let ending = this.ending.get_or_insert_with(|| {
            let (fs, path, mode) = (this.fs.clone(), this.path.clone(), this.mode);
            let (bytes, late) = (std::mem::take(&mut this.bytes), this.late.take());
            Box::pin(async move {
                if let Some(late) = late {
                    fs.open_write(&path, WriteMode::Truncate)
                        .await
                        .map_err(VfsError::into_io)?
                        .write_all(&late)
                        .await?;
                }
                let mut file = fs
                    .open_write(&path, mode)
                    .await
                    .map_err(VfsError::into_io)?;
                file.write_all(&bytes).await?;
                file.shutdown().await
            })
        });
        ending.as_mut().poll(cx)
    }
}

fn tree_id() -> BackendId {
    BackendId::Plugin {
        plugin: "test-drive".to_owned(),
        connection_id: None,
    }
}

fn in_tree(path: &str) -> VfsPath {
    VfsPath {
        backend: tree_id(),
        path: PathBuf::from(path),
    }
}

/// `tree` registered with the queue: its files and what it is called for.
fn serve(harness: &Harness, tree: Tree) -> (MemoryFs, Calls) {
    let (fs, calls) = (tree.fs.clone(), Arc::clone(&tree.calls));
    harness
        .queue
        .register(tree_id(), Backend::new(Arc::new(tree)));
    (fs, calls)
}

fn server_like() -> TreeFeatures {
    TreeFeatures {
        write: true,
        append: true,
        rename: true,
        rename_folders: true,
        mkdir: true,
        delete: true,
        ..TreeFeatures::default()
    }
}

fn whole() -> TreeFeatures {
    TreeFeatures {
        append: false,
        whole_writes: true,
        ..server_like()
    }
}

fn upload(on_conflict: Option<ConflictChoice>) -> JobSpec {
    JobSpec {
        kind: JobKind::Copy {
            sources: vec![mem(1, "/big.bin")],
            target: in_tree("/"),
        },
        options: JobOptions {
            on_conflict,
            ..JobOptions::default()
        },
    }
}

/// Cancels the first job seen in the middle of its file.
fn cancel_mid_file(harness: &Harness) {
    let mut done = false;
    harness.on_event(move |queue, event| {
        if let JobChange::Progress { progress } = &event.change
            && !done
            && progress.bytes_done > 0
            && progress.bytes_done < SIZE as u64
        {
            done = true;
            queue.cancel(event.job).expect("cancel");
        }
    });
}

fn writes(calls: &Calls) -> Vec<(PathBuf, WriteMode, Option<u64>)> {
    let calls = calls.lock().expect("calls");
    calls
        .iter()
        .filter_map(|call| match call {
            Call::Write(path, mode, size) => Some((path.clone(), *mode, *size)),
            Call::Rename(..) => None,
        })
        .collect()
}

#[tokio::test]
async fn an_upload_goes_through_a_part_whose_size_is_told_first() {
    let harness = Harness::start();
    let (fs, calls) = serve(&harness, Tree::new(server_like()));
    let data = payload(SIZE, 3);
    write(&harness.memory(1), "/big.bin", &data).await;
    let done = harness.run(upload(None)).await;
    assert_eq!(done.state, JobState::Completed, "{done:?}");
    assert_eq!(read(&fs, "/big.bin").await, data);
    assert!(!exists(&fs, "/big.bin.rcpart").await);
    assert_eq!(
        writes(&calls),
        [(
            PathBuf::from("/big.bin.rcpart"),
            WriteMode::CreateNew,
            Some(SIZE as u64)
        )]
    );
}

/// Acceptance: a cancelled upload keeps its part, and the next copy goes on from it.
#[tokio::test]
async fn a_cancelled_upload_keeps_its_part_and_the_next_one_continues_it() {
    let harness = Harness::start();
    let (fs, calls) = serve(&harness, Tree::new(server_like()));
    let data = payload(SIZE, 5);
    write(&harness.memory(1), "/big.bin", &data).await;
    cancel_mid_file(&harness);
    let cut = harness.run(upload(None)).await;
    assert_eq!(cut.state, JobState::Cancelled, "{cut:?}");
    assert!(!exists(&fs, "/big.bin").await);
    let part = read(&fs, "/big.bin.rcpart").await;
    assert!(!part.is_empty() && part.len() < SIZE, "{}", part.len());

    let done = harness.run(upload(Some(ConflictChoice::Resume))).await;
    assert_eq!(done.state, JobState::Completed, "{done:?}");
    assert_eq!(read(&fs, "/big.bin").await, data);
    assert!(!exists(&fs, "/big.bin.rcpart").await);
    let (path, mode, size) = writes(&calls).pop().expect("a second write");
    assert_eq!(path, Path::new("/big.bin.rcpart"));
    assert_eq!(mode, WriteMode::Append);
    assert_eq!(size, Some((SIZE - part.len()) as u64), "what is left");
}

/// Without `append` a part could not be continued, so none stays.
#[tokio::test]
async fn a_tree_that_does_not_append_keeps_no_part() {
    let harness = Harness::start();
    let features = TreeFeatures {
        append: false,
        ..server_like()
    };
    let (fs, _) = serve(&harness, Tree::new(features));
    write(&harness.memory(1), "/big.bin", &payload(SIZE, 5)).await;
    cancel_mid_file(&harness);
    let cut = harness.run(upload(None)).await;
    assert_eq!(cut.state, JobState::Cancelled, "{cut:?}");
    assert!(!exists(&fs, "/big.bin.rcpart").await);
    assert!(!exists(&fs, "/big.bin").await);
}

/// `whole_writes`: under its own name, no part and no rename.
#[tokio::test]
async fn a_whole_write_goes_under_its_own_name() {
    let harness = Harness::start();
    let (fs, calls) = serve(&harness, Tree::new(whole()));
    let data = payload(SIZE, 7);
    write(&harness.memory(1), "/big.bin", &data).await;
    let done = harness.run(upload(None)).await;
    assert_eq!(done.state, JobState::Completed, "{done:?}");
    assert_eq!(read(&fs, "/big.bin").await, data);
    assert_eq!(
        *calls.lock().expect("calls"),
        [Call::Write(
            PathBuf::from("/big.bin"),
            WriteMode::CreateNew,
            Some(SIZE as u64)
        )],
        "one write as a new file, nothing renamed"
    );
}

/// An overwrite cut short leaves the old file as it was.
#[tokio::test]
async fn a_whole_overwrite_cut_short_keeps_the_old_file() {
    let harness = Harness::start();
    let (fs, _) = serve(&harness, Tree::new(whole()));
    write(&fs, "/big.bin", b"the old file").await;
    write(&harness.memory(1), "/big.bin", &payload(SIZE, 7)).await;
    cancel_mid_file(&harness);
    let cut = harness.run(upload(Some(ConflictChoice::Overwrite))).await;
    assert_eq!(cut.state, JobState::Cancelled, "{cut:?}");
    assert_eq!(read(&fs, "/big.bin").await, b"the old file");
}

/// A file that takes the name while the new one is on its way is not replaced, not removed, and
/// asked about as any existing target is.
#[tokio::test]
async fn a_name_taken_during_a_whole_write_is_a_conflict() {
    let harness = Harness::start();
    let mut tree = Tree::new(whole());
    tree.late = Some(b"somebody else's".to_vec());
    let (fs, calls) = serve(&harness, tree);
    write(&harness.memory(1), "/big.bin", &payload(SIZE, 7)).await;
    let done = harness.run(upload(Some(ConflictChoice::Skip))).await;
    assert_eq!(done.state, JobState::Completed, "{done:?}");
    assert_eq!(done.skipped, 1);
    assert_eq!(read(&fs, "/big.bin").await, b"somebody else's");
    assert_eq!(writes(&calls)[0].1, WriteMode::CreateNew);
}

/// Without `rename_folders` a folder is walked into; the files in it are still renamed.
#[tokio::test]
async fn a_folder_moves_entry_by_entry_where_folders_are_not_renamed() {
    let harness = Harness::start();
    let features = TreeFeatures {
        rename_folders: false,
        ..server_like()
    };
    let (fs, calls) = serve(&harness, Tree::new(features));
    fs.mkdir(Path::new("/from/docs"), true).await.expect("dir");
    fs.mkdir(Path::new("/to"), true).await.expect("dir");
    write(&fs, "/from/docs/a.txt", b"a").await;
    let done = harness
        .run(JobSpec {
            kind: JobKind::Move {
                sources: vec![in_tree("/from/docs")],
                target: in_tree("/to"),
            },
            options: JobOptions::default(),
        })
        .await;
    assert_eq!(done.state, JobState::Completed, "{done:?}");
    assert_eq!(read(&fs, "/to/docs/a.txt").await, b"a");
    assert!(!exists(&fs, "/from/docs").await);
    assert_eq!(
        *calls.lock().expect("calls"),
        [Call::Rename(
            PathBuf::from("/from/docs/a.txt"),
            PathBuf::from("/to/docs/a.txt")
        )]
    );
}

/// An MCP call around the submission, or none.
struct Mcp(bool);

impl ReadGuards for Mcp {
    fn applies(&self) -> bool {
        self.0
    }
    fn guard(&self, _backend: &BackendId) -> ReadGuard {
        Arc::new(|_: &Path| None)
    }
    fn write_guard(&self, _backend: &BackendId, _what: Written) -> Option<ReadGuard> {
        Some(Arc::new(|_: &Path| None))
    }
}

/// Acceptance: a job the window submitted may ask, one an MCP call submitted never does.
#[tokio::test]
async fn only_a_job_of_the_window_gets_the_tree_that_asks() {
    for (mcp, asks) in [(false, true), (true, false)] {
        let harness = Harness::start();
        harness.queue.set_read_guards(Arc::new(Mcp(mcp)));
        let tree = Tree::new(server_like());
        let asked = Arc::clone(&tree.asked);
        serve(&harness, tree);
        write(&harness.memory(1), "/big.bin", b"x").await;
        let done = harness.run(upload(None)).await;
        assert_eq!(done.state, JobState::Completed, "{done:?}");
        assert_eq!(*asked.lock().expect("asked"), [asks], "mcp: {mcp}");
    }
}

/// A name Windows would turn into a device, a stream or another name is an ordinary one in a
/// tree. Copied into a local folder on Windows it fails, as a file and inside a folder, and the
/// rest is copied; elsewhere it stays as the tree has it.
#[tokio::test]
async fn names_windows_reserves_are_no_files_on_a_local_windows_disk() {
    let harness = Harness::start();
    harness.local();
    let (fs, _) = serve(&harness, Tree::new(server_like()));
    let reserved = ["/con", "/nul.txt", "/report.", "/notes:x", "/dir/aux"];
    for name in reserved.into_iter().chain(["/ok.txt", "/dir/ok.txt"]) {
        write(&fs, name, b"x").await;
    }
    let sources = [
        "/con", "/nul.txt", "/report.", "/notes:x", "/dir", "/ok.txt",
    ];
    let target = tempfile::tempdir().expect("temp dir");
    let done = harness
        .run(JobSpec {
            kind: JobKind::Copy {
                sources: sources.map(in_tree).to_vec(),
                target: VfsPath::local(target.path()),
            },
            options: JobOptions {
                on_error: ErrorPolicy::Skip,
                ..JobOptions::default()
            },
        })
        .await;
    assert_eq!(done.state, JobState::Completed, "{done:?}");
    assert!(target.path().join("ok.txt").is_file());
    assert!(target.path().join("dir/ok.txt").is_file());
    let codes: Vec<&str> = done.failures.iter().map(|f| f.code.as_str()).collect();
    if cfg!(windows) {
        assert_eq!(codes, ["invalid_name"; 5], "{done:?}");
        assert!(!target.path().join("notes").exists());
        assert!(!target.path().join("report").exists());
    } else {
        assert!(codes.is_empty(), "{done:?}");
        for name in reserved {
            assert!(target.path().join(&name[1..]).is_file(), "{name}");
        }
    }
}
