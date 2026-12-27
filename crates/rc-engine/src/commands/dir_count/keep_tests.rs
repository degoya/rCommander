//! RC-130-91: counted folder sizes and a running count while the panel reads its folder again.
//! The server in memory holds the walk of `/r/m` until a test lets it go on, so each test
//! decides what happens while that folder is counted.

use std::{
    path::Path,
    sync::{
        Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, SystemTime},
};

use rc_vfs::{BackendId, MemoryFs, Vfs, VfsPath, WriteMode};
use tokio::{io::AsyncWriteExt as _, sync::Semaphore};

use super::*;
use crate::{
    Command, Engine,
    flat::{FlatPlan, FlatSource},
    tabs::requests::SwapRequest,
    test_support,
};

const SERVER: BackendId = BackendId::Memory(91);
const LEFT: PanelId = PanelId::Left;

/// `/r` with the folders `a` (3 bytes), `m` (5) and `z` (7).
struct Held {
    inner: MemoryFs,
    /// One permit lets one walk of `/r/m` go on.
    gate: Semaphore,
    /// How often a walk came to `/r/m`.
    walks: AtomicUsize,
    /// The folders of `/r` whose time a listing has as it was before: Windows writes a folder's
    /// time into the listing of the folder above it only later.
    lagging: Mutex<HashMap<String, SystemTime>>,
    /// How often one entry was asked for by itself.
    asked: AtomicUsize,
}

#[async_trait::async_trait]
impl rc_vfs::testing::Forward for Held {
    fn inner(&self) -> &dyn Vfs {
        &self.inner
    }

    async fn list(&self, dir: &Path) -> rc_vfs::Result<Vec<Entry>> {
        if dir == Path::new("/r/m") {
            self.walks.fetch_add(1, Ordering::SeqCst);
            self.gate.acquire().await.expect("open").forget();
        }
        let mut entries = self.inner.list(dir).await?;
        if dir == Path::new("/r") {
            let lagging = self.lagging.lock().expect("lagging");
            for entry in &mut entries {
                if let Some(time) = lagging.get(&entry.name) {
                    entry.modified = Some(*time);
                }
            }
        }
        Ok(entries)
    }

    async fn stat(&self, path: &Path) -> rc_vfs::Result<Entry> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        self.inner.stat(path).await
    }
}

impl Held {
    async fn file(&self, path: &str, bytes: usize) {
        let mut file = self
            .inner
            .open_write(Path::new(path), WriteMode::CreateNew)
            .await
            .expect("create");
        file.write_all(&vec![1; bytes]).await.expect("write");
        file.shutdown().await.expect("close");
    }

    async fn folder(&self, path: &str) {
        self.inner
            .mkdir(Path::new(path), false)
            .await
            .expect("mkdir");
    }

    /// The folder's time is another one: something in it was made or removed.
    async fn touch(&self, path: &str, seconds: u64) {
        let time = SystemTime::UNIX_EPOCH + Duration::from_secs(seconds);
        self.inner
            .set_mtime(Path::new(path), time)
            .await
            .expect("time");
    }

    /// The listing of `/r` has `name` with the time `seconds` until [`Held::catch_up`].
    fn lag(&self, name: &str, seconds: u64) {
        let time = SystemTime::UNIX_EPOCH + Duration::from_secs(seconds);
        let mut lagging = self.lagging.lock().expect("lagging");
        lagging.insert(name.to_owned(), time);
    }

    /// The listing has every folder's own time.
    fn catch_up(&self) {
        self.lagging.lock().expect("lagging").clear();
    }

    /// Waits until `count` walks came to `/r/m`.
    async fn walked(&self, count: usize) {
        until("the walk", || self.walks.load(Ordering::SeqCst) >= count).await;
    }
}

async fn until(what: &str, holds: impl Fn() -> bool) {
    for _ in 0..500 {
        if holds() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("{what} did not come");
}

fn on_server(path: &str) -> VfsPath {
    VfsPath {
        backend: SERVER,
        path: path.into(),
    }
}

/// The left panel on `/r`.
async fn engine() -> (tempfile::TempDir, Engine, Arc<Held>) {
    let held = Arc::new(Held {
        inner: MemoryFs::new(),
        gate: Semaphore::new(0),
        walks: AtomicUsize::new(0),
        lagging: Mutex::default(),
        asked: AtomicUsize::new(0),
    });
    held.folder("/r").await;
    for (name, bytes) in [("a", 3), ("m", 5), ("z", 7)] {
        held.folder(&format!("/r/{name}")).await;
        held.file(&format!("/r/{name}/f"), bytes).await;
    }
    let (home, engine) = test_support::engine(&[]).await;
    let open: Arc<dyn Vfs> = held.clone();
    engine.inner.remotes.open().insert(SERVER, open);
    engine.show_path(LEFT, on_server("/r")).await.expect("/r");
    (home, engine, held)
}

fn sizes(engine: &Engine, panel: PanelId) -> Vec<(String, DirSize)> {
    let sizes = engine.panel(panel).dir_sizes;
    sizes
        .iter()
        .map(|(name, size)| (name.clone(), *size))
        .collect()
}

fn named(all: &[(&str, DirSize)]) -> Vec<(String, DirSize)> {
    all.iter()
        .map(|(name, size)| ((*name).to_owned(), *size))
        .collect()
}

/// Alt+Shift+Enter; `m` is being counted, `a` is shown and `z` waits.
async fn counting(engine: &Engine, held: &Held) {
    engine.count_dir_content(Some(LEFT));
    held.walked(1).await;
    let shown = named(&[
        ("a", DirSize::Bytes(3)),
        ("m", DirSize::Counting),
        ("z", DirSize::Counting),
    ]);
    until("a's size", || sizes(engine, LEFT) == shown).await;
}

/// Alt+Shift+Enter, and every folder counted.
async fn counted(engine: &Engine, held: &Held) {
    held.gate.add_permits(1);
    engine.count_dir_content(Some(LEFT));
    settled(engine, LEFT).await;
    assert_eq!(sizes(engine, LEFT), all_counted());
}

fn all_counted() -> Vec<(String, DirSize)> {
    named(&[
        ("a", DirSize::Bytes(3)),
        ("m", DirSize::Bytes(5)),
        ("z", DirSize::Bytes(7)),
    ])
}

async fn settled(engine: &Engine, panel: PanelId) {
    until("the end of the count", || {
        let sizes = engine.panel(panel).dir_sizes;
        !sizes.values().any(|size| *size == DirSize::Counting)
    })
    .await;
}

/// The panel reads its folder again by itself, as on the return to the window.
async fn reread(engine: &Engine) {
    let command = Command::Reread { panel: Some(LEFT) };
    engine.dispatch(command).await.expect("read again");
}

/// Issue #59: the same folder read again keeps the finished sizes and the running count.
#[tokio::test]
async fn the_same_folder_read_again_keeps_the_sizes_and_the_running_count() {
    let (_home, engine, held) = engine().await;
    counting(&engine, &held).await;
    reread(&engine).await;
    assert_eq!(
        sizes(&engine, LEFT),
        named(&[
            ("a", DirSize::Bytes(3)),
            ("m", DirSize::Counting),
            ("z", DirSize::Counting),
        ])
    );
    held.gate.add_permits(1);
    settled(&engine, LEFT).await;
    assert_eq!(sizes(&engine, LEFT), all_counted());
    assert_eq!(held.walks.load(Ordering::SeqCst), 1, "not counted anew");
    assert_eq!(held.asked.load(Ordering::SeqCst), 3, "asked once each");

    let before = engine.panel(LEFT).dir_sizes;
    reread(&engine).await;
    let after = engine.panel(LEFT).dir_sizes;
    assert!(Arc::ptr_eq(&before, &after), "nothing changed: no copy");
}

#[tokio::test]
async fn a_changed_folder_loses_its_size_a_new_one_joins_and_a_gone_one_leaves() {
    let (_home, engine, held) = engine().await;
    counted(&engine, &held).await;
    held.touch("/r/a", 1_000).await;
    held.folder("/r/new").await;
    held.inner
        .remove_dir(Path::new("/r/z"), true)
        .await
        .expect("removed");
    reread(&engine).await;
    assert_eq!(sizes(&engine, LEFT), named(&[("m", DirSize::Bytes(5))]));
    // Alt+Shift+Enter counts just what has no number.
    engine.count_dir_content(Some(LEFT));
    settled(&engine, LEFT).await;
    assert_eq!(
        sizes(&engine, LEFT),
        named(&[
            ("a", DirSize::Bytes(3)),
            ("m", DirSize::Bytes(5)),
            ("new", DirSize::Bytes(0)),
        ])
    );
    assert_eq!(held.walks.load(Ordering::SeqCst), 1);
}

/// The number of a folder that changed while it was counted would be a mix: it is counted once
/// more. One waiting for its turn is counted once, with what it holds by then.
#[tokio::test]
async fn a_folder_that_changes_while_it_is_counted_is_counted_once_more() {
    let (_home, engine, held) = engine().await;
    counting(&engine, &held).await;
    held.touch("/r/m", 1_000).await;
    held.touch("/r/z", 1_000).await;
    reread(&engine).await;
    held.gate.add_permits(1);
    held.walked(2).await;
    held.file("/r/m/g", 10).await;
    held.gate.add_permits(1);
    settled(&engine, LEFT).await;
    assert_eq!(
        sizes(&engine, LEFT),
        named(&[
            ("a", DirSize::Bytes(3)),
            ("m", DirSize::Bytes(15)),
            ("z", DirSize::Bytes(7)),
        ])
    );
}

/// The listing caught up with a folder that did not change: finished numbers stay.
#[tokio::test]
async fn a_time_the_listing_corrects_later_keeps_the_size() {
    let (_home, engine, held) = engine().await;
    for name in ["a", "m", "z"] {
        held.lag(name, 1_000);
    }
    reread(&engine).await;
    counted(&engine, &held).await;
    assert_eq!(held.asked.load(Ordering::SeqCst), 3, "once per count");
    // Esc with nothing left to count keeps the numbers and what they were counted at.
    engine.cancel_dir_sizes(Some(LEFT));
    held.catch_up();
    for _ in 0..3 {
        reread(&engine).await;
    }
    assert_eq!(sizes(&engine, LEFT), all_counted());
    assert_eq!(held.asked.load(Ordering::SeqCst), 3, "reading asks nothing");
    // A real change afterwards still takes the number.
    held.touch("/r/a", 2_000).await;
    reread(&engine).await;
    assert_eq!(
        sizes(&engine, LEFT),
        named(&[("m", DirSize::Bytes(5)), ("z", DirSize::Bytes(7))])
    );
}

/// Written into while it is counted, a folder whose time lags is counted once more all the same.
#[tokio::test]
async fn a_real_change_behind_a_lagging_time_is_seen() {
    let (_home, engine, held) = engine().await;
    held.lag("m", 1_000);
    reread(&engine).await;
    counting(&engine, &held).await;
    held.touch("/r/m", 2_000).await;
    held.catch_up();
    reread(&engine).await;
    held.gate.add_permits(1);
    held.walked(2).await;
    held.file("/r/m/g", 10).await;
    held.gate.add_permits(1);
    settled(&engine, LEFT).await;
    let counted = sizes(&engine, LEFT);
    assert_eq!(counted[1], ("m".to_owned(), DirSize::Bytes(15)));
}

/// The same while the folder is counted: it is not walked a second time.
#[tokio::test]
async fn a_time_the_listing_corrects_during_the_count_counts_nothing_twice() {
    let (_home, engine, held) = engine().await;
    held.lag("m", 1_000);
    reread(&engine).await;
    counting(&engine, &held).await;
    held.catch_up();
    reread(&engine).await;
    held.gate.add_permits(2);
    settled(&engine, LEFT).await;
    assert_eq!(sizes(&engine, LEFT), all_counted());
    assert_eq!(held.walks.load(Ordering::SeqCst), 1, "counted once");
}

/// Changed again during the second count, it stays uncounted: a folder something writes into all
/// the time is not counted for ever.
#[tokio::test]
async fn a_folder_that_keeps_changing_is_left_uncounted() {
    let (_home, engine, held) = engine().await;
    counting(&engine, &held).await;
    for walk in 1..=2 {
        held.walked(walk).await;
        held.touch("/r/m", 1_000 * walk as u64).await;
        reread(&engine).await;
        held.gate.add_permits(1);
    }
    settled(&engine, LEFT).await;
    assert_eq!(
        sizes(&engine, LEFT),
        named(&[("a", DirSize::Bytes(3)), ("z", DirSize::Bytes(7))])
    );
    assert_eq!(held.walks.load(Ordering::SeqCst), 2);
}

/// A folder deleted while it waits or is counted leaves, and the others are counted on.
#[tokio::test]
async fn a_folder_gone_while_it_is_counted_leaves_and_the_rest_goes_on() {
    let (_home, engine, held) = engine().await;
    counting(&engine, &held).await;
    held.inner
        .remove_dir(Path::new("/r/m"), true)
        .await
        .expect("removed");
    reread(&engine).await;
    held.folder("/r/m").await;
    reread(&engine).await;
    held.gate.add_permits(1);
    settled(&engine, LEFT).await;
    assert_eq!(
        sizes(&engine, LEFT),
        named(&[("a", DirSize::Bytes(3)), ("z", DirSize::Bytes(7))]),
        "the new folder of that name is not the one that was counted"
    );
}

/// Ctrl+R by hand and another folder end the count; what the old run finds never lands, not even
/// in the same folder counted anew.
#[tokio::test]
async fn reading_by_hand_and_another_folder_end_the_count() {
    let (_home, engine, held) = engine().await;
    counting(&engine, &held).await;
    let by_hand = Command::Refresh { panel: Some(LEFT) };
    engine.dispatch(by_hand).await.expect("read again");
    assert!(sizes(&engine, LEFT).is_empty());

    engine.count_dir_content(Some(LEFT));
    held.walked(2).await;
    for folder in ["/r/a", "/r"] {
        engine
            .show_path(LEFT, on_server(folder))
            .await
            .expect("shown");
    }
    held.gate.add_permits(5);
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(sizes(&engine, LEFT).is_empty());
    assert_eq!(held.walks.load(Ordering::SeqCst), 2, "no walk goes on");
}

/// Ctrl+U: the count goes along with its folder into the other panel.
#[tokio::test]
async fn a_count_goes_along_when_the_panels_swap() {
    let (_home, engine, held) = engine().await;
    counting(&engine, &held).await;
    let swap = Command::SwapPanels(SwapRequest { with_tabs: false });
    engine.dispatch(swap).await.expect("swapped");
    held.gate.add_permits(1);
    settled(&engine, PanelId::Right).await;
    assert_eq!(sizes(&engine, PanelId::Right), all_counted());
    assert!(sizes(&engine, LEFT).is_empty());
}

/// Folders in find results keep their numbers by the same rule.
#[tokio::test]
async fn a_flat_view_read_again_drops_the_number_of_a_changed_folder() {
    let (_home, engine, held) = engine().await;
    let plan = FlatPlan {
        stat: vec!["/r/a".into(), "/r/z".into()],
        ..FlatPlan::default()
    };
    let read = || {
        let flat = engine.panel(LEFT).flat;
        flat.is_some_and(|flat| !flat.loading)
    };
    engine
        .start_flat(LEFT, on_server("/r"), FlatSource::Paths, Arc::new(plan))
        .expect("flat");
    until("the flat view", read).await;
    engine.count_dir_content(Some(LEFT));
    settled(&engine, LEFT).await;
    let both = named(&[("a", DirSize::Bytes(3)), ("z", DirSize::Bytes(7))]);
    assert_eq!(sizes(&engine, LEFT), both);
    held.touch("/r/a", 1_000).await;
    reread(&engine).await;
    until("the flat view", read).await;
    assert_eq!(sizes(&engine, LEFT), named(&[("z", DirSize::Bytes(7))]));
}

/// A result belongs to the call that counted, not to a later one for the same name.
#[test]
fn a_late_result_does_not_land_in_a_later_count() {
    let mut counts = Counts::default();
    let name = "x".to_owned();
    let first = counts.mark(std::slice::from_ref(&name));
    let second = counts.mark(std::slice::from_ref(&name));
    assert!(!counts.begin(&name, &first));
    assert_eq!(counts.land(&name, &first), None);
    assert!(counts.begin(&name, &second));
    counts.note_change(&name);
    assert!(counts.changed(&name, &second));
    assert_eq!(counts.land(&name, &second), Some(false));
    assert_eq!(counts.land(&name, &second), None, "landed once");

    let last = counts.mark(std::slice::from_ref(&name));
    counts.end();
    assert!(last.stop.is_cancelled());
    assert_eq!(counts.land(&name, &last), None);
}
