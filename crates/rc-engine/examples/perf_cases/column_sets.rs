//! The column set's case (RC-100-90, `scripts/perf.sh --cases`): a folder listed and sorted in a
//! column set of 8 columns against the same in the full view, in the same run, through the
//! engine's commands. What a set costs the engine: the sets read for each folder entered (the
//! masks), the folder's `descript.ion` read for its comment column, and the keys only a set
//! sorts by. Drawing the columns is the window's and not measured here.
//!
//! `perf column-sets <work folder> <entries>` makes `<work folder>` (it must not exist) with
//! `files`, a folder of `<entries>` files (five extensions, 0 to 6 bytes, times spread over a
//! year, as `scripts/lib/perf.py` makes them) and a `descript.ion` with a comment for each, and a
//! database beside it with the set: name, extension, size, modified, created, accessed, rights
//! and comment. Then [`ROUNDS`] times, in each view in turn (which goes first changes from round
//! to round): the panel goes to the work folder, then into `files`, timed until the whole listing
//! (and in the set its comments) is there; then it sorts by size, date, extension and name. It
//! prints the median of the rounds, in milliseconds: `column_set_list_full`,
//! `column_set_list_set`, `column_set_sort_full`, `column_set_sort_set` (the four sorts
//! together), and the set's against the full view's in percent (`column_set_list_percent`,
//! `column_set_sort_percent`; the job's budget is 150); then the keys only the set sorts by,
//! `column_set_sort_created`, `column_set_sort_accessed` and `column_set_sort_comment`, and
//! `column_set_entries`.

use std::{
    collections::BTreeMap,
    error::Error,
    fmt::Write as _,
    path::Path,
    time::{Duration, Instant, SystemTime},
};

use rc_db::Db;
use rc_engine::{
    ColumnSetSpec, ColumnSetsOutcome, Command, Engine, Field, ListMode, Outcome, PanelId, SortKey,
};
use rc_vfs::VfsPath;

use super::LEFT;

/// The rounds the medians are taken over.
const ROUNDS: usize = 7;
/// The extensions the files take in turn, as `scripts/lib/perf.py`'s.
const EXTENSIONS: [&str; 5] = ["dat", "txt", "log", "bin", "jpg"];
/// The first modification time and the span the times are spread over (a year).
const FIRST_TIME: u64 = 1_600_000_000;
const SPAN: u64 = 365 * 24 * 3600;
/// The sorts both views time, in this order; the last one is the panel's order again.
const SORTS: [SortKey; 4] = [SortKey::Size, SortKey::Date, SortKey::Ext, SortKey::Name];
/// The sorts only the set offers, timed in the set alone.
const SET_SORTS: [(&str, SortKey); 3] = [
    ("column_set_sort_created", SortKey::Created),
    ("column_set_sort_accessed", SortKey::Accessed),
    ("column_set_sort_comment", SortKey::Comment),
];

pub(super) async fn run(dir: &Path, entries: usize) -> Result<(), Box<dyn Error>> {
    let files = dir.join("files");
    make(&files, entries)?;
    let db = Db::open(&dir.join("perf.db")).await?;
    let engine = Engine::open(VfsPath::local(dir), VfsPath::local(dir)).await?;
    engine.attach_db(db);
    let spec = ColumnSetSpec::of(&[
        Field::Name,
        Field::Ext,
        Field::Size,
        Field::Modified,
        Field::Created,
        Field::Accessed,
        Field::Rights,
        Field::Comment,
    ]);
    let create = Command::CreateColumnSet {
        name: "Perf".to_owned(),
        spec,
    };
    let Outcome::ColumnSets(answer) = engine.dispatch(create).await? else {
        return Err("column_sets.create answered something else".into());
    };
    let ColumnSetsOutcome::Saved { id } = *answer else {
        return Err("column_sets.create saved no set".into());
    };

    let mut times: BTreeMap<&'static str, Vec<f64>> = BTreeMap::new();
    for round in 0..ROUNDS {
        let mut views = [
            ("full", ListMode::Full),
            ("set", ListMode::Custom { set: id }),
        ];
        if round % 2 == 1 {
            views.reverse();
        }
        for (view, mode) in views {
            let full = view == "full";
            engine
                .dispatch(Command::SetListMode { panel: LEFT, mode })
                .await?;
            let up = Command::Navigate {
                panel: LEFT,
                path: dir.display().to_string(),
            };
            engine.dispatch(up).await?;
            let started = Instant::now();
            let into = Command::Navigate {
                panel: LEFT,
                path: files.display().to_string(),
            };
            engine.dispatch(into).await?;
            listed(&engine, &files, full).await?;
            let list = started.elapsed().as_secs_f64() * 1000.0;
            let mut sorts = 0.0;
            for key in SORTS {
                sorts += sort(&engine, key).await?;
            }
            let (list_name, sort_name) = if full {
                ("column_set_list_full", "column_set_sort_full")
            } else {
                ("column_set_list_set", "column_set_sort_set")
            };
            times.entry(list_name).or_default().push(list);
            times.entry(sort_name).or_default().push(sorts);
            if !full {
                for (name, key) in SET_SORTS {
                    let took = sort(&engine, key).await?;
                    times.entry(name).or_default().push(took);
                }
                // The panel's order again for the next round.
                sort(&engine, SortKey::Name).await?;
            }
        }
    }
    let of = |name: &str| median(times.get(name).map_or(&[][..], Vec::as_slice));
    let mut out = String::new();
    for name in [
        "column_set_list_full",
        "column_set_list_set",
        "column_set_sort_full",
        "column_set_sort_set",
    ] {
        writeln!(out, "{name}\t{:.1}", of(name))?;
    }
    for (name, set, full) in [
        (
            "column_set_list_percent",
            "column_set_list_set",
            "column_set_list_full",
        ),
        (
            "column_set_sort_percent",
            "column_set_sort_set",
            "column_set_sort_full",
        ),
    ] {
        writeln!(out, "{name}\t{:.0}", 100.0 * of(set) / of(full).max(0.001))?;
    }
    for (name, _) in SET_SORTS {
        writeln!(out, "{name}\t{:.1}", of(name))?;
    }
    writeln!(out, "column_set_entries\t{entries}")?;
    print!("{out}");
    Ok(())
}

/// Waits until the panel shows the whole of `files` - and, outside the full view, its comments.
async fn listed(engine: &Engine, files: &Path, full: bool) -> Result<(), Box<dyn Error>> {
    let give_up = Instant::now() + Duration::from_secs(60);
    loop {
        let panel = engine.panel(PanelId::Left);
        let there = panel.path.path.as_path() == files
            && panel.listing.is_none()
            && (full || panel.columns.comments.is_some());
        if there {
            return Ok(());
        }
        if Instant::now() > give_up {
            return Err("the listing did not end".into());
        }
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
}

/// The left panel sorted by `key`; how long it took, in milliseconds.
async fn sort(engine: &Engine, key: SortKey) -> Result<f64, Box<dyn Error>> {
    let started = Instant::now();
    let sort = Command::Sort {
        panel: LEFT,
        key,
        descending: Some(false),
    };
    engine.dispatch(sort).await?;
    Ok(started.elapsed().as_secs_f64() * 1000.0)
}

/// The median of `values`; 0 without any.
fn median(values: &[f64]) -> f64 {
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    sorted.get(sorted.len() / 2).copied().unwrap_or_default()
}

/// `files`, whose parent must not exist, with `entries` files and a comment for each.
fn make(files: &Path, entries: usize) -> std::io::Result<()> {
    if let Some(parent) = files.parent() {
        std::fs::create_dir(parent)?;
    }
    std::fs::create_dir(files)?;
    let mut comments = String::new();
    for index in 0..entries {
        let name = format!("f{index:07}.{}", EXTENSIONS[index % EXTENSIONS.len()]);
        let file = std::fs::File::create(files.join(&name))?;
        std::io::Write::write_all(&mut &file, &vec![b'x'; index % 7])?;
        let when = FIRST_TIME + (index as u64 * 7919) % SPAN;
        file.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(when))?;
        // Infallible: writing to a String.
        let _ = write!(comments, "{name} comment {index}\r\n");
    }
    std::fs::write(files.join("descript.ion"), comments)
}
