//! The archive search case of RC-100-93 (`scripts/perf.sh --cases`): the find-files search by
//! name with "Search archives" on, as the dialog runs it, over a large zip - and whether an
//! archive beside a folder holds up the search of the folder.
//!
//! `perf archive-search <work folder> <files>` takes `<work folder>/zip/big.zip` (made by
//! `scripts/lib/perf.py make-zip`), makes `<work folder>/tree` with `<files>` small files beside
//! it (it must not exist) and searches for `*.log` (a fifth of every name), each search with an
//! engine of its own on `<work folder>`, printing in ms:
//!
//! - `archive_search_zip`: the folder `zip` alone, archives on - the budget, under 3 s for a
//!   1-GiB zip of 100 000 entries; `archive_search_zip_hits` its hits;
//! - `archive_search_plain`: the folder `tree` alone, archives on;
//! - `archive_search_beside_off`: both (`tree` and the zip's folder), archives off;
//! - `archive_search_beside_on`: both, archives on, to the end, and
//!   `archive_search_beside_folder_last`: until the last hit outside the archive came - against
//!   `archive_search_plain` it tells what the archive cost the rest.
//!
//! Then `archive_search_zip_entries` (the entries the zip's search looked at),
//! `archive_search_files` and the resident memory peak (Linux). A search whose hits do not add
//! up is an error.

use std::{error::Error, path::Path, time::Instant};

use rc_engine::{Engine, SearchEvent, SearchQuery};
use rc_vfs::{BackendId, VfsPath};

use super::{LEFT, memory_kib};

/// The extensions of `scripts/lib/perf.py`, in turn; `log` is the fifth searched for.
const EXTENSIONS: [&str; 5] = ["dat", "txt", "log", "bin", "jpg"];
/// Files per folder of the tree.
const PER_FOLDER: usize = 1000;

/// What one search found and when.
struct Run {
    /// From the start to its `Finished`, in ms.
    all: f64,
    /// Until the last hit outside an archive, in ms.
    folder_last: f64,
    /// Hits outside an archive, and inside one.
    folder_hits: u64,
    archive_hits: u64,
    /// Entries the search looked at.
    entries: u64,
}

pub(super) async fn run(dir: &Path, files: usize) -> Result<(), Box<dyn Error>> {
    make_tree(&dir.join("tree"), files)?;
    let expected = (0..files)
        .filter(|index| EXTENSIONS[index % EXTENSIONS.len()] == "log")
        .count() as u64;

    let zip = search(dir, &["zip"], true).await?;
    println!("archive_search_zip\t{:.1}", zip.all);
    println!("archive_search_zip_hits\t{}", zip.archive_hits);
    let plain = search(dir, &["tree"], true).await?;
    println!("archive_search_plain\t{:.1}", plain.all);
    let off = search(dir, &["tree", "zip"], false).await?;
    println!("archive_search_beside_off\t{:.1}", off.all);
    let on = search(dir, &["tree", "zip"], true).await?;
    println!("archive_search_beside_on\t{:.1}", on.all);
    println!("archive_search_beside_folder_last\t{:.1}", on.folder_last);
    println!("archive_search_zip_entries\t{}", zip.entries);
    println!("archive_search_files\t{files}");
    if let Some(peak) = memory_kib("VmHWM") {
        println!("rss_peak_kib\t{peak}");
    }
    if zip.archive_hits == 0 {
        return Err("the search found nothing in the zip".into());
    }
    for (name, run, folder, archive) in [
        ("tree alone", &plain, expected, 0),
        ("archives off", &off, expected, 0),
        ("archives on", &on, expected, zip.archive_hits),
    ] {
        if run.folder_hits != folder || run.archive_hits != archive {
            return Err(format!(
                "{name}: {} hits in the folder and {} in the zip, wanted {folder} and {archive}",
                run.folder_hits, run.archive_hits
            )
            .into());
        }
    }
    Ok(())
}

/// The dialog's search for `*.log` from the folders `paths` of `dir`, with or without archives.
async fn search(dir: &Path, paths: &[&str], archives: bool) -> Result<Run, Box<dyn Error>> {
    let engine = Engine::open(VfsPath::local(dir), VfsPath::local(dir)).await?;
    let query = SearchQuery {
        name: "*.log".to_owned(),
        archives,
        ..SearchQuery::default()
    };
    let paths: Vec<String> = paths.iter().map(|path| (*path).to_owned()).collect();
    let started = Instant::now();
    let mut handle = engine.start_search(LEFT, &paths, &query).await?;
    let mut run = Run {
        all: 0.0,
        folder_last: 0.0,
        folder_hits: 0,
        archive_hits: 0,
        entries: 0,
    };
    while let Some(event) = handle.next().await {
        match event {
            SearchEvent::Hit(hit) => {
                if matches!(hit.path.backend, BackendId::Local) {
                    run.folder_hits += 1;
                    run.folder_last = started.elapsed().as_secs_f64() * 1000.0;
                } else {
                    run.archive_hits += 1;
                }
            }
            SearchEvent::Finished { stats, cancelled } => {
                run.all = started.elapsed().as_secs_f64() * 1000.0;
                run.entries = stats.entries;
                if cancelled {
                    return Err("the search was cancelled".into());
                }
            }
            SearchEvent::Progress { .. }
            | SearchEvent::Skipped { .. }
            | SearchEvent::Duplicates(_) => {}
        }
    }
    Ok(run)
}

/// `files` small files below `root`, which must not exist, [`PER_FOLDER`] to a folder, named
/// and sized as `scripts/lib/perf.py` names its entries.
fn make_tree(root: &Path, files: usize) -> std::io::Result<()> {
    std::fs::create_dir(root)?;
    for index in 0..files {
        let folder = root.join(format!("d{:04}", index / PER_FOLDER));
        if index % PER_FOLDER == 0 {
            std::fs::create_dir(&folder)?;
        }
        let name = format!("f{index:07}.{}", EXTENSIONS[index % EXTENSIONS.len()]);
        std::fs::write(folder.join(name), &b"xxxxxx"[..index % 7])?;
    }
    Ok(())
}
