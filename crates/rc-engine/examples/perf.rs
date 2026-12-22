//! The engine's part of the repeatable measurements (RC-080-04, `scripts/perf.sh`): a folder of
//! many entries listed, sorted, quick-searched, filtered and selected through the engine's
//! commands - what the window does, without the window.
//!
//! `cargo run --release -p rc-engine --example perf -- <folder> [<database>]` prints one line per
//! step, `<step>\t<milliseconds>`, then the number of entries and, on Linux, the resident memory
//! (`/proc/self/status`, in KiB): idle, after the listing, and its peak. The script makes the
//! folder and reads the lines.
//!
//! `first_rows` is the navigation into the folder until the panel shows its first rows, `list`
//! until the whole folder is there: a listing that runs long is shown as it arrives
//! (`commands/panel_listing.rs`; the local backend sends parts of 4096 entries, RC-110-66).
//!
//! `start` is the window's start without the window (`app/startup.rs`): from `main` until the
//! first panel's listing is there - the database opened (created and migrated when `<database>`
//! is new) and attached, the engine opened on the folder's parent, the stored settings and the
//! saved transfers read back. The idle memory is taken right after it, before the large folder
//! is listed.
//!
//! The cases of RC-080-46 (`scripts/perf.sh --cases`): `perf archive-pack <work folder> <files>`
//! packs a solid 7z and a `tar.xz` of many small files and `perf archive-unpack <work folder>
//! <format> <files>` unpacks one of them, each in a process of its own (`perf_cases/archive.rs`);
//! `perf ftp-viewer <MiB>` reads a large file on the in-process FTP server as the viewer does
//! (`perf_cases/ftp_viewer.rs`). The case of RC-110-63: `perf dir-sizes <work folder> <folders>`
//! counts the sizes of many small folders at once, as Alt+Shift+Enter does
//! (`perf_cases/dir_sizes.rs`). The case of RC-120-28: `perf git-folders <work folder> <changes>`
//! changes folders in a git working tree with the marks on, and times one settings read
//! (`perf_cases/git_folders.rs`).
//! The case of RC-120-27: `perf sftp-small <work folder> <files>
//! <host> <port> <user>` copies many small files to an SFTP server and back and deletes them
//! there (`perf_cases/sftp_small.rs`).
//! The cases of RC-100-88, RC-100-90 and RC-080-70: `perf tree <work folder> <folders>` reads the
//! folder tree's levels of a wide folder and of `/proc` (`perf_cases/tree.rs`), `perf column-sets
//! <work folder> <entries>` lists and sorts a folder in a column set of 8 columns against the
//! full view (`perf_cases/column_sets.rs`), `perf listing-flush <work folder> <entries>` times the
//! flushes of a listing that arrives in parts (`perf_cases/listing_flush.rs`); the tree and the
//! flushes on a current-thread runtime of their own, which `perf_cases/stall.rs` watches.
//! The cases of wave 120-w8: `perf archive-add <work folder>` adds 1 MiB to a large zip against
//! `cp` of it (RC-110-05, `perf_cases/archive_add.rs`); `perf archive-search <work folder>
//! <files>` searches a large zip by name and a folder beside it (RC-100-93,
//! `perf_cases/archive_search.rs`); `perf duplicates-usage <work folder> <files>` finds
//! duplicates by size and analyses the disk usage of a made tree (RC-100-98,
//! `perf_cases/duplicates_usage.rs`); `perf plugin-viewer <kind> <work folder> <cache folder>
//! <component> <manifest> <defaults> <MiB>` opens a large file with a bundled viewer plugin
//! (RC-100-12, `perf_cases/plugin_viewer.rs`, `scripts/perf.sh --plugins`), since wave 120-w10
//! also the Python, SQL, Makefile and server configuration viewers (RC-100-81).
//! The case of RC-120-88: `perf queue-batch <files>` puts a copy of many files into the queue, one
//! job per file, and reads it as the queue window does (`perf_cases/queue_batch.rs`).
//! `perf panel-lock <folder>` times how long a refresh and a filter of a large folder hold the
//! panels' state (`perf_cases/panel_lock.rs`).
//! The case of RC-110-65: `perf system-copy <work folder> <MiB> <files>` copies one large file
//! and many files of 2 MiB from disk to disk, once streamed and once through the operating
//! system's own copy (`perf_cases/system_copy.rs`, `scripts/perf.sh --copy`).
//! The case of RC-120-40: `perf packer-extract <work folder> <package> <MiB>` reads one large
//! stored entry through a packer plugin and out of a zip (`perf_cases/packer_extract.rs`,
//! `scripts/perf.sh --packer`).

use std::{
    error::Error,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use rc_db::Db;
use rc_engine::{
    Command, CursorStep, Engine, MaskRequest, PanelId, SortKey,
    quick_search::{MatchOptions, NameMatch, Seek, find},
};
use rc_vfs::VfsPath;

#[path = "perf_cases/archive.rs"]
mod archive;
#[path = "perf_cases/archive_add.rs"]
mod archive_add;
#[path = "perf_cases/archive_search.rs"]
mod archive_search;
#[path = "perf_cases/column_sets.rs"]
mod column_sets;
#[path = "perf_cases/dir_sizes.rs"]
mod dir_sizes;
#[path = "perf_cases/duplicates_usage.rs"]
mod duplicates_usage;
#[path = "perf_cases/ftp_viewer.rs"]
mod ftp_viewer;
#[path = "perf_cases/git_folders.rs"]
mod git_folders;
#[path = "perf_cases/listing_flush.rs"]
mod listing_flush;
#[path = "perf_cases/packer_extract.rs"]
mod packer_extract;
#[path = "perf_cases/panel_lock.rs"]
mod panel_lock;
#[path = "perf_cases/plugin_viewer.rs"]
mod plugin_viewer;
#[path = "perf_cases/queue_batch.rs"]
mod queue_batch;
#[path = "perf_cases/sftp_small.rs"]
mod sftp_small;
#[path = "perf_cases/stall.rs"]
mod stall;
#[path = "perf_cases/system_copy.rs"]
mod system_copy;
#[path = "perf_cases/tree.rs"]
mod tree;

const LEFT: Option<PanelId> = Some(PanelId::Left);

/// Runs `step` and prints how long it took.
async fn timed<T, F>(name: &str, step: F) -> T
where
    F: std::future::Future<Output = T>,
{
    let started = Instant::now();
    let answer = step.await;
    println!("{name}\t{:.1}", started.elapsed().as_secs_f64() * 1000.0);
    answer
}

/// A quick search for `text` over the left panel's entries, from the top, as the window runs it.
fn quick_search(engine: &Engine, name: &str, text: &str) {
    let entries = engine.panel(PanelId::Left).entries;
    let started = Instant::now();
    let found = NameMatch::quick_search(text, MatchOptions::default())
        .and_then(|matcher| find(&entries, &matcher, 0, Seek::Here));
    let took = started.elapsed().as_secs_f64() * 1000.0;
    println!("{name}\t{took:.1}\t{}", found.map_or(-1, |at| at as i64));
}

/// What `/proc/self/status` says of `field` (`VmRSS`, `VmHWM`), in KiB; `None` elsewhere.
fn memory_kib(field: &str) -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    status
        .lines()
        .find_map(|line| line.strip_prefix(field)?.strip_prefix(':'))
        .and_then(|value| value.trim().trim_end_matches("kB").trim().parse().ok())
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let started = Instant::now();
    let mut args = std::env::args_os().skip(1).map(PathBuf::from);
    let folder = args.next().ok_or("usage: perf <folder> [<database>]")?;
    let number = |arg: Option<PathBuf>| -> Result<u64, Box<dyn Error>> {
        Ok(arg
            .ok_or("a number is missing")?
            .to_string_lossy()
            .parse()?)
    };
    if folder.as_os_str() == "archive-pack" {
        let dir = args
            .next()
            .ok_or("usage: perf archive-pack <work folder> <files>")?;
        let files = usize::try_from(number(args.next())?)?;
        return archive::pack(&dir, files).await;
    }
    if folder.as_os_str() == "archive-unpack" {
        let usage = "usage: perf archive-unpack <work folder> <format> <files>";
        let dir = args.next().ok_or(usage)?;
        let format = args.next().ok_or(usage)?;
        let files = usize::try_from(number(args.next())?)?;
        return archive::unpack(&dir, &format.to_string_lossy(), files).await;
    }
    if folder.as_os_str() == "ftp-viewer" {
        return ftp_viewer::run(number(args.next())?).await;
    }
    if folder.as_os_str() == "dir-sizes" {
        let dir = args
            .next()
            .ok_or("usage: perf dir-sizes <work folder> <folders>")?;
        let folders = usize::try_from(number(args.next())?)?;
        return dir_sizes::run(&dir, folders).await;
    }
    if folder.as_os_str() == "queue-batch" {
        return queue_batch::run(usize::try_from(number(args.next())?)?);
    }
    if folder.as_os_str() == "panel-lock" {
        return panel_lock::run(&args.next().ok_or("usage: perf panel-lock <folder>")?).await;
    }
    if folder.as_os_str() == "git-folders" {
        let dir = args
            .next()
            .ok_or("usage: perf git-folders <work folder> <changes>")?;
        let changes = usize::try_from(number(args.next())?)?;
        return git_folders::run(&dir, changes).await;
    }
    if folder.as_os_str() == "sftp-small" {
        let usage = "usage: perf sftp-small <work folder> <files> <host> <port> <user>";
        let dir = args.next().ok_or(usage)?;
        let files = usize::try_from(number(args.next())?)?;
        let text = |arg: Option<PathBuf>| -> Result<String, &'static str> {
            Ok(arg.ok_or(usage)?.to_string_lossy().into_owned())
        };
        let server = sftp_small::Server {
            host: text(args.next())?,
            port: u16::try_from(number(args.next())?)?,
            user: text(args.next())?,
        };
        return sftp_small::run(&dir, files, &server).await;
    }
    if folder.as_os_str() == "tree" {
        let dir = args
            .next()
            .ok_or("usage: perf tree <work folder> <folders>")?;
        let folders = usize::try_from(number(args.next())?)?;
        return tree::run(&dir, folders);
    }
    if folder.as_os_str() == "column-sets" {
        let dir = args
            .next()
            .ok_or("usage: perf column-sets <work folder> <entries>")?;
        let entries = usize::try_from(number(args.next())?)?;
        return column_sets::run(&dir, entries).await;
    }
    if folder.as_os_str() == "listing-flush" {
        let dir = args
            .next()
            .ok_or("usage: perf listing-flush <work folder> <entries>")?;
        let entries = usize::try_from(number(args.next())?)?;
        return listing_flush::run(&dir, entries);
    }
    if folder.as_os_str() == "archive-add" {
        let dir = args.next().ok_or("usage: perf archive-add <work folder>")?;
        return archive_add::run(&dir).await;
    }
    if folder.as_os_str() == "archive-search" {
        let dir = args
            .next()
            .ok_or("usage: perf archive-search <work folder> <files>")?;
        let files = usize::try_from(number(args.next())?)?;
        return archive_search::run(&dir, files).await;
    }
    if folder.as_os_str() == "duplicates-usage" {
        let dir = args
            .next()
            .ok_or("usage: perf duplicates-usage <work folder> <files>")?;
        let files = usize::try_from(number(args.next())?)?;
        return duplicates_usage::run(&dir, files).await;
    }
    if folder.as_os_str() == "system-copy" {
        let usage = "usage: perf system-copy <work folder> <MiB> <files>";
        let dir = args.next().ok_or(usage)?;
        let mib = number(args.next())?;
        let files = usize::try_from(number(args.next())?)?;
        return system_copy::run(&dir, mib, files).await;
    }
    if folder.as_os_str() == "packer-extract" {
        let usage = "usage: perf packer-extract <work folder> <package> <MiB>";
        let dir = args.next().ok_or(usage)?;
        let package = args.next().ok_or(usage)?;
        return packer_extract::run(&dir, &package, number(args.next())?).await;
    }
    if folder.as_os_str() == "plugin-viewer" {
        let usage = "usage: perf plugin-viewer <kind> <work folder> <cache folder> <component> \
                     <manifest> <defaults> <MiB>";
        let kind = args.next().ok_or(usage)?;
        let kind = kind.to_string_lossy();
        let paths: Vec<PathBuf> = args.by_ref().take(5).collect();
        let [dir, cache, component, manifest, defaults] = paths.as_slice() else {
            return Err(usage.into());
        };
        let setup = plugin_viewer::Setup {
            kind: &kind,
            dir,
            cache,
            component,
            manifest,
            defaults,
            mib: number(args.next())?,
        };
        return plugin_viewer::run(&setup).await;
    }
    let database = args.next();
    let db = match &database {
        Some(path) => Some(Db::open(path).await?),
        None => None,
    };
    let start = folder.parent().unwrap_or(Path::new("/")).to_path_buf();
    let engine = timed(
        "open",
        Engine::open(VfsPath::local(&start), VfsPath::local(&start)),
    )
    .await?;
    if let Some(db) = db {
        engine.attach_db(db);
        engine.restore_settings().await;
        engine.restore_transfers().await?;
    }
    println!("start\t{:.1}", started.elapsed().as_secs_f64() * 1000.0);
    let idle_rss = memory_kib("VmRSS");
    let path = folder.display().to_string();
    // The panel shows what arrived once the listing runs past `FIRST_SHOWN` and takes in the rest
    // on its own (RC-060-02, RC-110-66): the navigation's answer is the first rows, the listing's
    // end the whole folder, which the steps after it need.
    let listing = Instant::now();
    timed(
        "first_rows",
        engine.dispatch(Command::Navigate { panel: LEFT, path }),
    )
    .await?;
    while engine.panel(PanelId::Left).listing.is_some() {
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    println!("list\t{:.1}", listing.elapsed().as_secs_f64() * 1000.0);
    let entries = engine.panel(PanelId::Left).entries.len();
    let listed_rss = memory_kib("VmRSS");
    for (name, key) in [
        ("sort_size", SortKey::Size),
        ("sort_date", SortKey::Date),
        ("sort_ext", SortKey::Ext),
        ("sort_name", SortKey::Name),
    ] {
        let sort = Command::Sort {
            panel: LEFT,
            key,
            descending: None,
        };
        timed(name, engine.dispatch(sort)).await?;
    }
    // A name near the end, and one that is not there: the whole list is read.
    let last = format!("f{:07}", entries.saturating_sub(1));
    quick_search(&engine, "quick_search_last", &last);
    quick_search(&engine, "quick_search_missing", "no-such-name");
    let filter = Command::Filter {
        panel: LEFT,
        pattern: Some("*5.dat".to_owned()),
        last: false,
    };
    timed("filter", engine.dispatch(filter)).await?;
    let all = Command::Filter {
        panel: LEFT,
        pattern: None,
        last: false,
    };
    timed("filter_off", engine.dispatch(all)).await?;
    let select = Command::SelectByMask(MaskRequest {
        panel: LEFT,
        mask: Some("*.*".to_owned()),
    });
    timed("select_all_mask", engine.dispatch(select)).await?;
    // With every entry selected (RC-080-45): a cursor step answers the selection without a
    // copy, a refresh keeps it through one index, a toggle of one name copies nothing shared.
    let step = Command::MoveCursor {
        panel: LEFT,
        step: CursorStep::Down,
    };
    timed("cursor_step_selected", engine.dispatch(step)).await?;
    let refresh = Command::Refresh { panel: LEFT };
    timed("refresh_selected", engine.dispatch(refresh)).await?;
    // The first entry `scripts/lib/perf.py` makes.
    let toggle = Command::ToggleSelection {
        panel: LEFT,
        names: vec!["f0000000.dat".to_owned()],
    };
    timed("toggle_selected", engine.dispatch(toggle)).await?;
    timed(
        "deselect_all",
        engine.dispatch(Command::DeselectAll { panel: LEFT }),
    )
    .await?;
    timed("refresh", engine.dispatch(Command::Refresh { panel: LEFT })).await?;
    println!("entries\t{entries}");
    if let Some(rss) = idle_rss {
        println!("rss_idle_kib\t{rss}");
    }
    if let Some(rss) = listed_rss {
        println!("rss_after_list_kib\t{rss}");
    }
    if let Some(peak) = memory_kib("VmHWM") {
        println!("rss_peak_kib\t{peak}");
    }
    Ok(())
}
