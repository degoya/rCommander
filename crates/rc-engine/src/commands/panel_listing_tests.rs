//! RC-060-02: a listing that runs long shows its first entries, the rest arrives in the panel's
//! order, and a panel that moves on ends it.

use std::{
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
    time::SystemTime,
};

use async_trait::async_trait;
use rc_vfs::{
    BackendId, Capabilities, EntryKind, ReadStream, SetAttributes, WriteMode, WriteStream,
};
use tokio::sync::{Semaphore, mpsc::Sender};

use super::follow::{fits, grown, swap_in};
use super::*;
use crate::sort::OFF_THREAD;
use crate::{DirSize, EngineEvent, Outcome, PanelId, PanelState, SortKey, test_support};

/// Batches of [`Trickle::BATCH`] files, the later ones sorting first; the last one also holds
/// the folder `sub`.
const BATCHES: usize = 3;

/// How a [`Trickle`] listing goes on once the gate opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ending {
    /// The other batches, then the end.
    Complete,
    /// `permission_denied` instead of the second batch.
    Fails,
    /// The other batches, then one more after another until nobody listens.
    Endless,
}

/// A server folder `/big` that sends its first batch at once and the rest when the test opens
/// the gate.
struct Trickle {
    gate: Arc<Semaphore>,
    /// The listing found its receiver gone.
    stopped: Arc<AtomicBool>,
    ending: Ending,
    /// Files per batch.
    size: usize,
}

impl Trickle {
    const BATCH: usize = 50;

    fn batch(&self, index: usize) -> Vec<Entry> {
        let first = (BATCHES - 1 - index) * self.size;
        let mut batch: Vec<Entry> = (first..first + self.size)
            .map(|number| entry(&format!("f{number:03}"), EntryKind::File))
            .collect();
        if index == BATCHES - 1 {
            batch.push(entry("sub", EntryKind::Dir));
        }
        batch
    }
}

fn entry(name: &str, kind: EntryKind) -> Entry {
    Entry {
        size: 1,
        ..Entry::new(name.to_owned(), kind)
    }
}

fn unsupported<T>(path: &Path) -> rc_vfs::Result<T> {
    Err(VfsError::Unsupported {
        path: path.to_path_buf(),
        operation: "anything but listing",
    })
}

#[async_trait]
impl Vfs for Trickle {
    fn capabilities(&self) -> Capabilities {
        Capabilities {
            rename_across_dirs: false,
            symlinks: false,
            case_sensitive: true,
            unix_mode: false,
            set_mtime: false,
            free_space: false,
        }
    }
    async fn list(&self, _: &Path) -> rc_vfs::Result<Vec<Entry>> {
        Ok((0..BATCHES).flat_map(|index| self.batch(index)).collect())
    }
    async fn list_batches(&self, dir: &Path, batches: Sender<Vec<Entry>>) -> rc_vfs::Result<()> {
        for index in 0.. {
            if index == 1 {
                if let Ok(permit) = self.gate.acquire().await {
                    permit.forget();
                }
                if self.ending == Ending::Fails {
                    return Err(VfsError::PermissionDenied {
                        path: dir.to_path_buf(),
                    });
                }
            }
            let batch = if index < BATCHES {
                self.batch(index)
            } else if self.ending == Ending::Endless {
                vec![entry(&format!("g{index:09}"), EntryKind::File)]
            } else {
                break;
            };
            if batches.send(batch).await.is_err() {
                self.stopped.store(true, Ordering::SeqCst);
                break;
            }
        }
        Ok(())
    }
    async fn stat(&self, path: &Path) -> rc_vfs::Result<Entry> {
        unsupported(path)
    }
    async fn open_read(&self, path: &Path) -> rc_vfs::Result<ReadStream> {
        unsupported(path)
    }
    async fn open_write(&self, path: &Path, _: WriteMode) -> rc_vfs::Result<WriteStream> {
        unsupported(path)
    }
    async fn mkdir(&self, path: &Path, _: bool) -> rc_vfs::Result<()> {
        unsupported(path)
    }
    async fn rename(&self, from: &Path, _: &Path) -> rc_vfs::Result<()> {
        unsupported(from)
    }
    async fn remove_file(&self, path: &Path) -> rc_vfs::Result<()> {
        unsupported(path)
    }
    async fn remove_dir(&self, path: &Path, _: bool) -> rc_vfs::Result<()> {
        unsupported(path)
    }
    async fn set_mtime(&self, path: &Path, _: SystemTime) -> rc_vfs::Result<()> {
        unsupported(path)
    }
    async fn set_attributes(&self, path: &Path, _: SetAttributes) -> rc_vfs::Result<()> {
        unsupported(path)
    }
}

const SERVER: BackendId = BackendId::Ftp { connection_id: 7 };

fn on_server(path: &str) -> VfsPath {
    VfsPath {
        backend: SERVER,
        path: path.into(),
    }
}

/// The engine, the gate, the stop flag and the folder both panels start in.
type Setup = (Engine, Arc<Semaphore>, Arc<AtomicBool>, tempfile::TempDir);

/// An engine whose connection 7 is a [`Trickle`] that goes on as `ending` says.
async fn engine_with(ending: Ending) -> Setup {
    engine_sized(ending, Trickle::BATCH).await
}

/// [`engine_with`], with batches of `size` files.
async fn engine_sized(ending: Ending, size: usize) -> Setup {
    let home = tempfile::tempdir().expect("temp dir");
    let engine = test_support::headless(home.path()).await;
    let (gate, stopped) = (
        Arc::new(Semaphore::new(0)),
        Arc::new(AtomicBool::new(false)),
    );
    let trickle: Arc<dyn Vfs> = Arc::new(Trickle {
        gate: Arc::clone(&gate),
        stopped: Arc::clone(&stopped),
        ending,
        size,
    });
    engine.inner.remotes.open().insert(SERVER, trickle);
    (engine, gate, stopped, home)
}

fn names(state: &PanelState) -> Vec<String> {
    state
        .entries
        .iter()
        .map(|entry| entry.name.clone())
        .collect()
}

/// Waits until `done` holds, or fails the test after five seconds.
async fn until(what: &str, done: impl Fn() -> bool) {
    for _ in 0..500 {
        if done() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("{what} did not happen");
}

#[tokio::test]
async fn a_long_listing_shows_its_first_entries_and_the_rest_in_order() {
    let (engine, gate, _, _home) = engine_with(Ending::Complete).await;
    let Outcome::Panel(shown) = engine
        .show_path(PanelId::Left, on_server("/big"))
        .await
        .expect("shown")
    else {
        panic!("a panel");
    };
    assert!(shown.loading, "{shown:?}");
    assert_eq!(shown.entry_count, Trickle::BATCH);
    let first = engine.panel(PanelId::Left);
    assert_eq!(names(&first)[0], "f100", "the first batch, sorted");
    engine
        .toggle_selection(Some(PanelId::Left), &["f120".to_owned()])
        .expect("selected while arriving");

    gate.add_permits(BATCHES);
    until("the listing's end", || {
        engine.panel(PanelId::Left).listing.is_none()
    })
    .await;
    let done = engine.panel(PanelId::Left);
    let mut expected: Vec<String> = (0..BATCHES * Trickle::BATCH)
        .map(|number| format!("f{number:03}"))
        .collect();
    expected.insert(0, "sub".to_owned());
    assert_eq!(names(&done), expected, "folders first, then by name");
    assert!(done.selection.contains("f120"), "the selection stays");
    assert_eq!(
        done.cursor, 0,
        "nobody moved the cursor: it stays at the top"
    );
    assert!(!engine.panel_state(Some(PanelId::Left)).loading);
}

/// The entry just left arrives in the last batch, after the cursor was put at the top.
#[tokio::test]
async fn the_cursor_finds_the_folder_just_left_when_it_arrives() {
    let (engine, gate, _, _home) = engine_with(Ending::Complete).await;
    engine.state().panel_mut(PanelId::Left).path = on_server("/big/f010");
    engine
        .show_path(PanelId::Left, on_server("/big"))
        .await
        .expect("shown");
    gate.add_permits(BATCHES);
    until("the folder just left under the cursor", || {
        let state = engine.panel(PanelId::Left);
        state.listing.is_none()
            && state
                .cursor_entry()
                .is_some_and(|entry| entry.name == "f010")
    })
    .await;
}

#[tokio::test]
async fn a_second_navigation_ends_the_running_listing() {
    let (engine, gate, stopped, home) = engine_with(Ending::Endless).await;
    engine
        .show_path(PanelId::Left, on_server("/big"))
        .await
        .expect("shown");
    let Outcome::Panel(local) = engine
        .show_path(PanelId::Left, VfsPath::local(home.path()))
        .await
        .expect("navigated on")
    else {
        panic!("a panel");
    };
    assert!(!local.loading);
    gate.add_permits(BATCHES);
    until("the listing to stop", || stopped.load(Ordering::SeqCst)).await;
    let state = engine.panel(PanelId::Left);
    assert_eq!(state.path, VfsPath::local(home.path()));
    assert!(state.listing.is_none());
}

#[tokio::test]
async fn a_listing_that_breaks_off_keeps_what_arrived_and_says_why() {
    let (engine, gate, _, _home) = engine_with(Ending::Fails).await;
    let mut events = engine.subscribe();
    engine
        .show_path(PanelId::Left, on_server("/big"))
        .await
        .expect("shown before the failure");
    gate.add_permits(1);
    let code = loop {
        match tokio::time::timeout(Duration::from_secs(5), events.recv()).await {
            Ok(Ok(EngineEvent::ListingFailed { panel, code })) => {
                assert_eq!(panel, PanelId::Left);
                break code;
            }
            Ok(Ok(_)) => {}
            other => panic!("no failure announced: {other:?}"),
        }
    };
    assert_eq!(code, "permission_denied");
    let state = engine.panel(PanelId::Left);
    assert_eq!(state.entries.len(), Trickle::BATCH, "what arrived stays");
    assert!(state.listing.is_none());
}

#[tokio::test]
async fn a_quick_listing_is_shown_complete_at_once() {
    let home = tempfile::tempdir().expect("temp dir");
    std::fs::write(home.path().join("a.txt"), b"x").expect("write");
    let engine = test_support::headless(home.path()).await;
    let Outcome::Panel(shown) = engine
        .show_path(PanelId::Left, VfsPath::local(home.path()))
        .await
        .expect("shown")
    else {
        panic!("a panel");
    };
    assert!(!shown.loading);
    assert_eq!(shown.entry_count, 1);
}

fn names_of(entries: &[Entry]) -> Vec<&str> {
    entries.iter().map(|entry| entry.name.as_str()).collect()
}

/// RC-110-93: what arrived is merged in while more is to come, and the last flush hands the
/// entries over - the listing is held once by then, not once in the panel and once here.
#[test]
fn the_last_flush_hands_the_entries_over_and_keeps_no_copy() {
    let (order, names) = (SortOrder::default(), Names::WINDOWS);
    let mut sorting = Sorting {
        found: vec![entry("b", EntryKind::File), entry("d", EntryKind::File)],
        sorted_as: Some((order, names)),
        fresh: vec![entry("c", EntryKind::File), entry("a", EntryKind::File)],
    };
    let shown = sorting.sorted(order, names, false);
    assert_eq!(names_of(&shown), ["a", "b", "c", "d"]);
    assert_eq!(
        names_of(&sorting.found),
        ["a", "b", "c", "d"],
        "kept to merge into"
    );
    sorting.fresh.push(entry("e", EntryKind::File));
    let last = sorting.sorted(order, names, true);
    assert_eq!(names_of(&last), ["a", "b", "c", "d", "e"]);
    assert!(
        sorting.found.is_empty() && sorting.fresh.is_empty(),
        "nothing held twice"
    );
}

/// RC-130-70: `sort.folders_by_name` switched while a listing arrives sorts what is there anew.
#[test]
fn folders_kept_by_name_meanwhile_sort_what_arrived_anew() {
    let order = SortOrder {
        key: SortKey::Name,
        descending: true,
    };
    let mut sorting = Sorting {
        found: vec![entry("c", EntryKind::Dir), entry("a", EntryKind::Dir)],
        sorted_as: Some((order, Names::WINDOWS)),
        fresh: vec![entry("f", EntryKind::File), entry("b", EntryKind::Dir)],
    };
    let names = Names {
        folders_by_name: true,
        ..Names::WINDOWS
    };
    let shown = sorting.sorted(order, names, false);
    assert_eq!(names_of(&shown), ["a", "b", "c", "f"]);
}

/// RC-110-93: the batches are kept in the order they came, hidden entries left out unless shown.
#[test]
fn batches_are_kept_in_order_without_the_hidden_entries() {
    let dir = on_server("/big");
    let hidden = Entry {
        hidden: true,
        ..entry(".h", EntryKind::File)
    };
    let mut found = Vec::new();
    keep(
        &mut found,
        vec![entry("b", EntryKind::File), hidden.clone()],
        false,
        &dir,
    );
    keep(
        &mut found,
        vec![hidden.clone(), entry("a", EntryKind::File)],
        false,
        &dir,
    );
    assert_eq!(names_of(&found), ["b", "a"]);
    keep(&mut found, vec![hidden], true, &dir);
    assert_eq!(names_of(&found), ["b", "a", ".h"]);
}

/// RC-120-44: the listing is prepared off the lock from a copy of the panel; at the swap the
/// panel keeps the cursor, the selection and the counted folder sizes it has by then, and hands
/// back what it showed before, to be freed off the lock.
#[test]
fn a_listing_prepared_off_the_lock_keeps_what_the_panel_has_at_the_swap() {
    let mut panel = PanelState::showing(
        on_server("/big"),
        vec![entry("b", EntryKind::File), entry("d", EntryKind::File)],
    );
    panel.listing = Some(7);
    let mut placing = Placing {
        wanted: None,
        placed: Some("b".to_owned()),
    };
    let all = ["a", "b", "c", "d"].map(|name| entry(name, EntryKind::File));
    let mut arrived = vec![entry("sub", EntryKind::Dir)];
    arrived.extend(all);
    let prepared = grown(panel.clone(), arrived);

    // Meanwhile the cursor moves, an entry is selected and a folder counted.
    panel.cursor = 1;
    panel.selection.insert("b".to_owned());
    Arc::make_mut(&mut panel.dir_sizes).insert("sub".to_owned(), DirSize::Bytes(7));
    assert!(fits(&panel, &prepared), "same order, same filters");
    let before = swap_in(&mut panel, prepared, Some(7), &mut placing);

    assert_eq!(names(&panel), ["sub", "a", "b", "c", "d"]);
    assert_eq!(
        panel.cursor_entry().map(|entry| entry.name.as_str()),
        Some("d"),
        "moved by someone: the cursor stays on its entry"
    );
    assert_eq!(placing.placed.as_deref(), Some("d"));
    assert!(panel.selection.contains("b"), "the selection stays");
    assert_eq!(panel.dir_sizes.get("sub"), Some(&DirSize::Bytes(7)));
    assert_eq!(panel.listing, Some(7), "still arriving");
    assert_eq!(names(&before), ["b", "d"], "what it showed, handed back");
}

/// RC-120-44: a listing prepared in one order no longer fits a panel sorted or filtered another
/// way meanwhile; the flush leaves it to the next one, the last flush prepares it again.
#[test]
fn a_listing_prepared_before_a_sort_or_a_filter_does_not_fit() {
    let panel = PanelState::showing(on_server("/big"), vec![entry("a", EntryKind::File)]);
    let arrived = vec![entry("a", EntryKind::File), entry("b", EntryKind::File)];
    let prepared = grown(panel.clone(), arrived);
    assert!(fits(&panel, &prepared));

    let mut sorted = panel.clone();
    sorted.sort = SortOrder {
        key: SortKey::Size,
        descending: true,
    };
    assert!(!fits(&sorted, &prepared), "sorted another way");
    let mut filtered = panel;
    filtered.set_filter(Some("a".to_owned()));
    assert!(!fits(&filtered, &prepared), "filtered meanwhile");
}

/// RC-120-44: a listing long enough for its flushes to run on the blocking pool arrives whole,
/// in the panel's order, the selection kept.
#[tokio::test]
async fn a_listing_flushed_on_the_blocking_pool_arrives_whole_and_in_order() {
    let (engine, gate, _, _home) = engine_sized(Ending::Complete, OFF_THREAD).await;
    engine
        .show_path(PanelId::Left, on_server("/big"))
        .await
        .expect("shown");
    assert!(
        engine.panel(PanelId::Left).listing.is_some(),
        "still arriving"
    );
    let chosen = format!("f{:03}", (BATCHES - 1) * OFF_THREAD + 5);
    engine
        .toggle_selection(Some(PanelId::Left), std::slice::from_ref(&chosen))
        .expect("selected while arriving");

    gate.add_permits(BATCHES);
    until("the listing's end", || {
        engine.panel(PanelId::Left).listing.is_none()
    })
    .await;
    let done = engine.panel(PanelId::Left);
    assert_eq!(done.entries.len(), BATCHES * OFF_THREAD + 1);
    assert_eq!(done.entries[0].name, "sub", "folders first");
    let mut in_order = done.entries.to_vec();
    sort_entries(&mut in_order, done.sort, names_for(&done.path));
    assert!(in_order[..] == done.entries[..], "in the panel's order");
    assert!(
        done.selection.contains(chosen.as_str()),
        "the selection stays"
    );
}
