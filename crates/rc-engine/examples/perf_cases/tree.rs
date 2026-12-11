//! The folder tree's case (RC-100-88, `scripts/perf.sh --cases`): the levels a tree shows, read
//! through [`Engine::tree_children`] as the window's tree reads them (`app/tree.rs`, `TreeCall::Load`:
//! one level each time a folder unfolds, the chain from the root down to the panel's folder
//! when the tree opens), on a wide folder and on `/proc`.
//!
//! `perf tree <work folder> <folders>` makes `<work folder>` (it must not exist) with `wide`, a
//! folder of `<folders>` sub-folders and as many files, then reads on a current-thread runtime of
//! its own (`stall.rs`) and prints, in milliseconds: `tree_root` (the root's level, `/`, the first
//! a tree shows), `tree_open` (every level from the root down to `wide`, one after the other, as a
//! tree opened on `wide` reads them), `tree_wide` (the level of `wide` alone, a part of
//! `tree_open`), `tree_wide_kept` (it once more, from the engine's store), `tree_proc` (`/proc`'s
//! level) and `tree_proc_unfold` (the longest of its first [`UNFOLD`] sub-folders unfolded) where
//! there is a `/proc`, `tree_step_max` (the longest level of them all) and `tree_stall_max` (the
//! longest time the runtime's thread was held meanwhile); then `tree_stall_over` (holds over
//! [`STEP_BUDGET`]) and `tree_folders` (the sub-folders the level of `wide` holds). A level of
//! `wide` that does not hold its folders is an error.
//!
//! What the window does with a level - its rows in the tree, on the UI thread - is the GUI's
//! and not measured here; the engine's part is the level, and the window waits for none of it
//! (the level comes as a message).

use std::{
    error::Error,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use rc_engine::{
    Engine,
    tree::{MAX_LEVEL, TreeLevel},
};
use rc_vfs::VfsPath;

use super::stall::{Stall, ms_since, on_one_thread};

/// The sub-folders of `/proc` unfolded after its own level.
const UNFOLD: usize = 100;
/// The longest a step may hold the runtime's thread (the job's 100 ms).
const STEP_BUDGET: Duration = Duration::from_millis(100);

pub(super) fn run(dir: &Path, folders: usize) -> Result<(), Box<dyn Error>> {
    let dir = dir.to_path_buf();
    on_one_thread("perf.tree", move || measure(dir, folders))
}

async fn measure(dir: PathBuf, folders: usize) -> Result<(), Box<dyn Error>> {
    let wide = dir.join("wide");
    make(&wide, folders)?;
    let engine = Engine::open(VfsPath::local(&dir), VfsPath::local(&dir)).await?;
    let stall = Stall::watch(STEP_BUDGET);
    let mut longest = 0.0_f64;

    let chain: Vec<&Path> = {
        let mut chain: Vec<&Path> = wide.ancestors().collect();
        chain.reverse();
        chain
    };
    let started = Instant::now();
    let mut root = None;
    let mut last = None;
    for folder in &chain {
        let (level, took) = read_level(&engine, folder, &mut longest).await?;
        root = root.or(Some(took));
        last = Some((level, took));
    }
    println!("tree_root\t{:.1}", root.unwrap_or_default());
    println!("tree_open\t{:.1}", ms_since(started));
    let (level, took) = last.ok_or("the chain down to the wide folder is empty")?;
    println!("tree_wide\t{took:.1}");
    let (_, kept) = read_level(&engine, &wide, &mut longest).await?;
    println!("tree_wide_kept\t{kept:.1}");
    let expected = folders.min(MAX_LEVEL);
    if level.children.len() != expected {
        return Err(format!(
            "the level holds {} folders, the folder {expected}",
            level.children.len()
        )
        .into());
    }

    let proc = Path::new("/proc");
    if proc.is_dir() {
        let (level, took) = read_level(&engine, proc, &mut longest).await?;
        println!("tree_proc\t{took:.1}");
        let mut unfold = 0.0_f64;
        for child in level
            .children
            .iter()
            .filter(|child| !child.link)
            .take(UNFOLD)
        {
            let started = Instant::now();
            // A process may end meanwhile, a folder refuse its listing: a step all the same.
            let _ = engine
                .tree_children(&VfsPath::local(proc.join(&child.name)))
                .await;
            unfold = unfold.max(ms_since(started));
        }
        longest = longest.max(unfold);
        println!("tree_proc_unfold\t{unfold:.1}");
    }
    // The ticker's last wake: a hold just before is counted.
    tokio::time::sleep(Duration::from_millis(5)).await;
    println!("tree_step_max\t{longest:.1}");
    println!("tree_stall_max\t{:.1}", stall.longest_ms());
    println!("tree_stall_over\t{}", stall.over_budget());
    println!("tree_folders\t{}", level.children.len());
    Ok(())
}

/// The level of `folder` and how long it took; `longest` keeps the longest.
async fn read_level(
    engine: &Engine,
    folder: &Path,
    longest: &mut f64,
) -> Result<(TreeLevel, f64), Box<dyn Error>> {
    let started = Instant::now();
    let level = engine.tree_children(&VfsPath::local(folder)).await?;
    let took = ms_since(started);
    *longest = longest.max(took);
    Ok((level, took))
}

/// `wide`, whose parent must not exist, with `folders` empty sub-folders and as many empty files.
fn make(wide: &Path, folders: usize) -> std::io::Result<()> {
    if let Some(parent) = wide.parent() {
        std::fs::create_dir(parent)?;
    }
    std::fs::create_dir(wide)?;
    for index in 0..folders {
        std::fs::create_dir(wide.join(format!("d{index:07}")))?;
        std::fs::File::create(wide.join(format!("f{index:07}.dat")))?;
    }
    Ok(())
}
