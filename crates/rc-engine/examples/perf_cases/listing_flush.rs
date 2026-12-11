//! The flushes of a listing that arrives in parts (RC-080-70, `scripts/perf.sh --cases`). A
//! local listing comes in parts of 4096 entries (RC-110-66); one that runs past 200 ms is shown
//! with what arrived and a task of the engine takes in the rest
//! (`commands/panel_listing.rs`): every flush sorts what came since the last one, merges it into
//! the sorted rest (`sort::merge_sorted`) and hands the panel its copy - for a long listing on
//! the blocking pool, the runtime's thread holding only the swap (RC-120-44). The case runs on a
//! current-thread runtime of its own and a ticker there (`stall.rs`) measures the longest hold
//! from the navigation's answer to the listing's end: the longest flush, or longer when anything
//! else held the thread as long.
//!
//! `perf listing-flush <work folder> <entries>` makes `<work folder>` (it must not exist) with
//! `files`, a folder of `<entries>` empty files, and navigates a panel there. It prints, in
//! milliseconds, `flush_first_rows` (until the navigation answers with the first rows) and
//! `flush_list` (until the whole listing is there), then `flush_count` (the panel's listing
//! events meanwhile, one per flush), `flush_longest` (the longest hold of the thread),
//! `flush_over_budget` (holds over [`FLUSH_BUDGET`]), `flush_entries` and the resident memory
//! peak. A listing that is not whole at its end is an error.

use std::{
    error::Error,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use rc_engine::{Command, Engine, EngineEvent, PanelChange, PanelId};
use rc_vfs::VfsPath;
use tokio::sync::broadcast::error::RecvError;

use super::{
    LEFT, memory_kib,
    stall::{Stall, ms_since, on_one_thread},
};

/// The longest a flush may take (the job's 50 ms).
const FLUSH_BUDGET: Duration = Duration::from_millis(50);
/// How long the listing may take at most.
const GIVE_UP: Duration = Duration::from_secs(600);
/// The extensions the files take in turn, as `scripts/lib/perf.py`'s.
const EXTENSIONS: [&str; 5] = ["dat", "txt", "log", "bin", "jpg"];

pub(super) fn run(dir: &Path, entries: usize) -> Result<(), Box<dyn Error>> {
    let dir = dir.to_path_buf();
    on_one_thread("perf.listing_flush", move || measure(dir, entries))
}

async fn measure(dir: PathBuf, entries: usize) -> Result<(), Box<dyn Error>> {
    let files = dir.join("files");
    make(&files, entries)?;
    let engine = Engine::open(VfsPath::local(&dir), VfsPath::local(&dir)).await?;
    let flushes = Arc::new(AtomicU64::new(0));
    let counter = tokio::spawn({
        let (mut events, flushes) = (engine.subscribe(), Arc::clone(&flushes));
        async move {
            loop {
                match events.recv().await {
                    Ok(EngineEvent::Panel {
                        panel: PanelId::Left,
                        change: PanelChange::Listing,
                    }) => {
                        flushes.fetch_add(1, Ordering::Relaxed);
                    }
                    Ok(_) => {}
                    Err(RecvError::Lagged(missed)) => {
                        flushes.fetch_add(missed, Ordering::Relaxed);
                    }
                    Err(RecvError::Closed) => return,
                }
            }
        }
    });
    let started = Instant::now();
    let navigate = Command::Navigate {
        panel: LEFT,
        path: files.display().to_string(),
    };
    engine.dispatch(navigate).await?;
    println!("flush_first_rows\t{:.1}", ms_since(started));
    // From here on the runtime's thread holds the flushes; the first rows' sort is not one.
    let stall = Stall::watch(FLUSH_BUDGET);
    while engine.panel(PanelId::Left).listing.is_some() {
        if started.elapsed() > GIVE_UP {
            return Err("the listing did not end".into());
        }
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    println!("flush_list\t{:.1}", ms_since(started));
    // The ticker's last wake and the counter's last event.
    tokio::time::sleep(Duration::from_millis(5)).await;
    counter.abort();
    let shown = engine.panel(PanelId::Left).entries.len();
    if shown != entries {
        return Err(format!("the panel shows {shown} entries, the folder holds {entries}").into());
    }
    println!("flush_count\t{}", flushes.load(Ordering::Relaxed));
    println!("flush_longest\t{:.1}", stall.longest_ms());
    println!("flush_over_budget\t{}", stall.over_budget());
    println!("flush_entries\t{entries}");
    if let Some(peak) = memory_kib("VmHWM") {
        println!("rss_peak_kib\t{peak}");
    }
    Ok(())
}

/// `files`, whose parent must not exist, with `entries` empty files.
fn make(files: &Path, entries: usize) -> std::io::Result<()> {
    if let Some(parent) = files.parent() {
        std::fs::create_dir(parent)?;
    }
    std::fs::create_dir(files)?;
    for index in 0..entries {
        let name = format!("f{index:07}.{}", EXTENSIONS[index % EXTENSIONS.len()]);
        std::fs::File::create(files.join(name))?;
    }
    Ok(())
}
