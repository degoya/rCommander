//! The clean-up case of RC-100-98 (`scripts/perf.sh --cases`): duplicates by size over many
//! files, as the find-files dialog's "Find duplicate files" searches them, and the disk-usage
//! analysis (Ctrl+Shift+L) of the same tree as its window reads it - the time to the first
//! numbers, the time to the end, and how long one read of the tree holds it while the walk goes
//! on (the window reads it every 200 ms, `rc_engine::disk_usage::REFRESH_EVERY`).
//!
//! `perf duplicates-usage <work folder> <files>` makes `<work folder>` (it must not exist) with
//! `<files>` files of 0 to 999 bytes, 100 to a folder, in three levels of folders (a tree made on
//! Linux in place of the job's `C:\Users`), then prints in ms `dup_size` (the duplicate search
//! by size, until its `Finished`), `dup_groups`, `dup_grouped` (the files in the groups),
//! `dup_truncated` (1 when more files matched than are compared), `dup_files`; `usage_first`
//! (until the tree holds a first file), `usage_all` (until the walk ended), `usage_read_max_us`
//! (in microseconds: the longest read of the root's rows, the window's look at the tree, taken
//! every 200 ms during the walk), `usage_files`, `usage_folders` and the resident memory peak
//! (Linux). Sums that are not what the tree holds are an error.

use std::{
    error::Error,
    path::Path,
    time::{Duration, Instant},
};

use rc_engine::{
    Engine, PanelId, SearchEvent, SearchQuery,
    disk_usage::{SizeBy, UsageTree},
    search::DuplicateQuery,
};
use rc_vfs::VfsPath;

use super::{LEFT, memory_kib};

/// Files per leaf folder; ten leaves to a middle folder, ten middle folders to a top one.
const PER_FOLDER: usize = 100;
/// The sizes the files take in turn, so each size is a group of duplicates.
const SIZES: usize = 1000;
/// How often the window reads the tree.
const LOOK_EVERY: Duration = Duration::from_millis(200);
/// How long the walk may take at most.
const GIVE_UP: Duration = Duration::from_secs(600);
/// The largest files the window keeps (`disk_usage.largest_files`' default).
const LARGEST: usize = 100;

pub(super) async fn run(dir: &Path, files: usize) -> Result<(), Box<dyn Error>> {
    let (bytes, folders) = make(dir, files)?;
    let engine = Engine::open(VfsPath::local(dir), VfsPath::local(dir)).await?;
    duplicates(&engine, files).await?;
    usage(&engine, files, bytes, folders).await?;
    if let Some(peak) = memory_kib("VmHWM") {
        println!("rss_peak_kib\t{peak}");
    }
    Ok(())
}

/// The dialog's duplicate search by size over the panel's folder.
async fn duplicates(engine: &Engine, files: usize) -> Result<(), Box<dyn Error>> {
    let query = SearchQuery {
        duplicates: Some(DuplicateQuery {
            size: true,
            ..DuplicateQuery::default()
        }),
        ..SearchQuery::default()
    };
    let started = Instant::now();
    let mut handle = engine.start_search(LEFT, &[], &query).await?;
    let (mut groups, mut grouped) = (0_u64, 0_u64);
    while let Some(event) = handle.next().await {
        match event {
            SearchEvent::Duplicates(group) => {
                groups += 1;
                grouped += group.files.len() as u64;
            }
            SearchEvent::Finished { stats, cancelled } => {
                println!("dup_size\t{}", ms(started));
                println!("dup_truncated\t{}", u8::from(stats.truncated));
                if cancelled {
                    return Err("the duplicate search was cancelled".into());
                }
            }
            SearchEvent::Hit(_) | SearchEvent::Progress { .. } | SearchEvent::Skipped { .. } => {}
        }
    }
    println!("dup_groups\t{groups}");
    println!("dup_grouped\t{grouped}");
    println!("dup_files\t{files}");
    let sizes = files.min(SIZES) as u64;
    if grouped != files as u64 && files >= 2 * SIZES {
        return Err(
            format!("{grouped} of {files} files in {groups} groups of {sizes} sizes").into(),
        );
    }
    Ok(())
}

/// The disk-usage analysis of the panel's folder, read as its window reads it.
async fn usage(
    engine: &Engine,
    files: usize,
    bytes: u64,
    folders: usize,
) -> Result<(), Box<dyn Error>> {
    let started = Instant::now();
    let handle = engine.start_disk_usage(Some(PanelId::Left), None, LARGEST)?;
    let mut first = None;
    let mut read_max = Duration::ZERO;
    let mut looked = Instant::now();
    loop {
        if first.is_none() && handle.read(|tree| root_files(tree) > 0) {
            first = Some(ms(started));
        }
        if handle.finished() {
            break;
        }
        if looked.elapsed() >= LOOK_EVERY {
            let reading = Instant::now();
            let rows = handle.read(|tree| tree.rows(UsageTree::ROOT, SizeBy::Bytes));
            read_max = read_max.max(reading.elapsed());
            drop(rows);
            looked = Instant::now();
        }
        if started.elapsed() > GIVE_UP {
            handle.cancel();
            return Err("the disk-usage walk did not end".into());
        }
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    let all = ms(started);
    let (usage, failed) = handle.read(|tree| {
        let root = tree.node(UsageTree::ROOT);
        (root.map(|node| node.usage), tree.failed())
    });
    let usage = usage.unwrap_or_default();
    if let Some(first) = first {
        println!("usage_first\t{first}");
    }
    println!("usage_all\t{all}");
    println!("usage_read_max_us\t{}", read_max.as_micros());
    println!("usage_files\t{}", usage.files);
    println!("usage_folders\t{}", usage.dirs);
    if let Some(code) = failed {
        return Err(format!("the disk-usage walk failed: {code}").into());
    }
    if usage.files != files as u64 || usage.bytes != bytes || usage.dirs != folders as u64 {
        return Err(format!(
            "counted {} files of {} bytes in {} folders, the tree holds {files} of {bytes} in \
             {folders}",
            usage.files, usage.bytes, usage.dirs
        )
        .into());
    }
    Ok(())
}

/// The files the tree's root holds so far.
fn root_files(tree: &UsageTree) -> u64 {
    tree.node(UsageTree::ROOT)
        .map_or(0, |node| node.usage.files)
}

/// `files` files below `dir`, which must not exist: `a<t>/b<m>/c<l>/f<index>.dat`,
/// [`PER_FOLDER`] to a leaf, sized `index % SIZES` bytes; their bytes and the folders below
/// `dir`.
fn make(dir: &Path, files: usize) -> std::io::Result<(u64, usize)> {
    std::fs::create_dir(dir)?;
    let (mut bytes, mut folders) = (0_u64, 0_usize);
    let filler = vec![b'x'; SIZES];
    for index in 0..files {
        let leaf = index / PER_FOLDER;
        let (top, middle) = (leaf / 100, leaf / 10 % 10);
        let folder = dir
            .join(format!("a{top:04}"))
            .join(format!("b{middle}"))
            .join(format!("c{}", leaf % 10));
        if index % PER_FOLDER == 0 {
            // A new leaf; a new middle folder every ten leaves, a new top one every hundred.
            folders +=
                1 + usize::from(leaf.is_multiple_of(10)) + usize::from(leaf.is_multiple_of(100));
            std::fs::create_dir_all(&folder)?;
        }
        let size = index % SIZES;
        std::fs::write(folder.join(format!("f{index:07}.dat")), &filler[..size])?;
        bytes += size as u64;
    }
    Ok((bytes, folders))
}

fn ms(since: Instant) -> String {
    format!("{:.1}", since.elapsed().as_secs_f64() * 1000.0)
}
