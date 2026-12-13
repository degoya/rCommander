//! The measurement of the thumbnails view (RC-100-89, `scripts/perf.sh --thumbnails`): a folder
//! of large JPEGs loaded as the grid loads it, without the window. It stands in for the job's
//! "a folder of 2 000 JPEGs shows its visible tiles in under 1 s, scrolling keeps 30 frames a
//! second, the memory grows by at most 64 MiB" and for `docs/performance.md`'s folder of 5 000
//! photos.
//!
//! What runs is the window's own path from the listing on: the keys (`key.rs`), the loads a few at
//! a time behind one gate (`gate.rs`: by the machine's cores, eight at most) with the screen's
//! tiles as the wanted ones, those shown before the row below (`load.rs`, `wanted.rs`: read whole
//! through the engine, decoded off the thread - a JPEG at a fraction of its size, `jpeg.rs` -,
//! written to the disk cache behind the tile's way back), and the 64 MiB cache of tiles
//! (`cache.rs`). A screen is a half-width panel on a 1920 x 1080 screen at the default 96-pixel
//! tile: [`COLUMNS`] by [`ROWS`] tiles shown and one row more asked for, as `asked_rows` does. Not
//! measured: the drawing of the tiles and the widget tree - the window's frame rate; what the
//! window's own thread does for the tiles per frame is `thumbs_frame_cache_us`, the cache's lookups
//! of one screen.
//!
//! Two passes, both with the disk cache on as the settings have it by default: the first on a
//! new disk cache, the second with a new cache of tiles on the disk cache the first filled - a
//! restart. Each loads the first screen, then pages through the whole folder a screen at a time,
//! each screen loaded before the next. The photos are [`DISTINCT`] encoded ones under every
//! name, so their bytes come from the page cache; a cold disk adds its reading.
//!
//! The first screen's time is also split (RC-120-48, `stages.rs`): `<pass>_first_sum_lookup`,
//! `_read`, `_decode`, `_scale` and `_write` are the disk cache's lookups, the files read, the
//! decoding, the scaling and the disk cache's writes of that screen's loads, each summed over
//! the loads - they run `thumbs_at_once` at a time, so the sums come to about that many times
//! the screen's own time; `thumbs_tile_*_us` are the same parts per tile over the whole first
//! pass. The memory's rise is told apart as far as `/proc/self/status` does: after the first
//! screen alone (`rss_first_rise_kib`), the anonymous pages - the heap and the stacks - against
//! the file-backed ones (`rss_anon_rise_kib`, `rss_file_rise_kib`), and what stays once the
//! tiles are let go (`rss_dropped_rise_kib`): what the allocator keeps of the loads' buffers,
//! not the tiles.
//!
//! Environment: `RC_PERF_THUMBS_DIR` the work folder (default a temporary one; the photos in
//! `photos/` stay for the next run, the disk cache in `tiles/` is made new),
//! `RC_PERF_THUMBS_FILES` (2000), `RC_PERF_THUMBS_SIDE` the photos' longer side (6000: 6000 x
//! 4000, 24 MP, without an EXIF thumbnail, so each is decoded at an eighth of its sides),
//! `RC_PERF_THUMBS_AT_ONCE` the loads at once (the machine's own; 2 is what it was until
//! RC-120-48, for a comparison). It
//! prints `<name>\t<value>` lines: `thumbs_*` in ms unless named otherwise, `rss_*` in KiB
//! (Linux).

use std::{
    io::Cursor,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

use ::image::{ImageFormat as Codec, Rgb, RgbImage};
use iced::widget::image::Handle;
use rc_engine::{Engine, VfsPath};
use rc_vfs::{LocalFs, Vfs as _};
use tokio::task::JoinSet;

use super::{Gate, Job, Loaded, Rank, Wanted, load};
use crate::app::thumbnails::{
    ThumbSettings,
    cache::{MEMORY_BYTES, TileCache},
    disk::DiskCache,
    gate,
    key::{self, Source, ThumbKey},
    stages::{Stage, counted},
};

/// Tiles in a row of the grid: 950 pixels of panel over 108-pixel cells.
const COLUMNS: usize = 8;
/// Rows on screen: about 900 pixels of list over 128-pixel cells.
const ROWS: usize = 7;
/// The tiles shown on one screen.
const VISIBLE: usize = COLUMNS * ROWS;
/// The tiles asked for: those shown and one row below.
const ASKED: usize = VISIBLE + COLUMNS;
/// Photos encoded; the rest are hard links to them under their own names (a copy where the
/// file system has none), so the folder takes the room of these few.
const DISTINCT: usize = 8;

/// A number from the environment, or `default`.
fn setting(name: &str, default: usize) -> usize {
    std::env::var(name)
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(default)
}

/// What `/proc/self/status` says of `field` (`VmRSS`, `VmHWM`), in KiB; `None` elsewhere.
fn memory_kib(field: &str) -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    status
        .lines()
        .find_map(|line| line.strip_prefix(field)?.strip_prefix(':'))
        .and_then(|value| value.trim().trim_end_matches("kB").trim().parse().ok())
}

/// The stages' lines: the name each has in the output.
const STAGES: [(Stage, &str); 5] = [
    (Stage::DiskRead, "lookup"),
    (Stage::Read, "read"),
    (Stage::Decode, "decode"),
    (Stage::Scale, "scale"),
    (Stage::DiskWrite, "write"),
];

/// What every stage took so far, summed over the loads, and how often it ran.
fn stages_now() -> [(Duration, u64); 5] {
    STAGES.map(|(stage, _)| counted::of(stage))
}

/// A JPEG of `width` by `height`: gradients with a grain, so it compresses as a photo does.
fn photo(width: u32, height: u32, seed: u64) -> Vec<u8> {
    let mut state = 0x9e37_79b9_7f4a_7c15_u64 ^ seed.wrapping_mul(0x2545_f491_4f6c_dd1d);
    let image = RgbImage::from_fn(width, height, |x, y| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        let grain = (state & 0x0f) as u8;
        Rgb([
            ((x * 255 / width) as u8).wrapping_add(grain),
            ((y * 255 / height) as u8).wrapping_add(grain),
            (((x + y) / 16) as u8).wrapping_add(seed as u8),
        ])
    });
    let mut bytes = Vec::new();
    image
        .write_to(&mut Cursor::new(&mut bytes), Codec::Jpeg)
        .expect("encode");
    bytes
}

/// `files` photos in `dir`, those already there kept; their bytes in all.
fn photos(dir: &Path, files: usize, side: u32) -> u64 {
    std::fs::create_dir_all(dir).expect("mkdir");
    let name = |index: usize| dir.join(format!("p{index:05}.jpg"));
    for index in 0..files {
        let path = name(index);
        if path.exists() {
            continue;
        }
        if index < DISTINCT {
            let bytes = photo(side, side * 2 / 3, index as u64);
            std::fs::write(&path, bytes).expect("write");
        } else {
            let original = name(index % DISTINCT);
            if std::fs::hard_link(&original, &path).is_err() {
                std::fs::copy(&original, &path).expect("copy");
            }
        }
    }
    (0..files)
        .map(|index| std::fs::metadata(name(index)).expect("stat").len())
        .sum()
}

/// One pass's loads: what every load is handed.
struct Pass {
    engine: Engine,
    disk: Option<DiskCache>,
    disk_limit: u64,
    wanted: Wanted,
    gate: Arc<Gate>,
}

/// One screen loaded: until its shown tiles and until all asked were in, the tiles loaded, and
/// those that got none or were passed over.
struct Screen {
    visible: Duration,
    all: Duration,
    loaded: usize,
    missing: usize,
}

/// Asks for `keys` as the window asks for one screen and waits until every load ended.
async fn screen(pass: &Pass, cache: &mut TileCache<Handle>, keys: &[ThumbKey]) -> Screen {
    let started = Instant::now();
    let rank = |index| {
        if index < VISIBLE {
            Rank::Shown
        } else {
            Rank::Ahead
        }
    };
    let ranked = keys.iter().cloned().enumerate();
    pass.wanted
        .set(ranked.map(|(index, key)| (key, rank(index))).collect());
    let mut loads = JoinSet::new();
    for (index, key) in keys.iter().enumerate() {
        if !cache.want(key) {
            continue;
        }
        let job = Job {
            key: key.clone(),
            source: Source::Picture,
            engine: pass.engine.clone(),
            disk: pass.disk.clone(),
            disk_limit: pass.disk_limit,
            wanted: pass.wanted.clone(),
            gate: Arc::clone(&pass.gate),
        };
        loads.spawn(async move { (index, load(job).await) });
    }
    let mut done = Screen {
        visible: Duration::ZERO,
        all: Duration::ZERO,
        loaded: 0,
        missing: 0,
    };
    while let Some(ended) = loads.join_next().await {
        let (index, loaded) = ended.expect("a load");
        let key = &keys[index];
        match loaded {
            Loaded::Tile(tile, bytes) => {
                cache.fill(key, Some((tile, bytes)));
                done.loaded += 1;
            }
            Loaded::None => {
                cache.fill(key, None);
                done.missing += 1;
            }
            Loaded::Skipped => {
                cache.forget(key);
                done.missing += 1;
            }
        }
        if index < VISIBLE {
            done.visible = started.elapsed();
        }
    }
    done.all = started.elapsed();
    done
}

/// The first screen, then the folder a screen at a time; prints the pass's lines as `name_*`,
/// and the memory's rise over `rss_before` after the first screen when that is given.
async fn run_pass(
    pass: &Pass,
    cache: &mut TileCache<Handle>,
    keys: &[ThumbKey],
    name: &str,
    rss_before: Option<u64>,
) {
    let stages_before = stages_now();
    let first = screen(pass, cache, &keys[..ASKED.min(keys.len())]).await;
    println!("{name}_first_visible\t{}", ms(first.visible));
    println!("{name}_first_asked\t{}", ms(first.all));
    println!("{name}_first_tiles\t{}", first.loaded);
    // The writes to the disk cache run behind the tiles: counted once they are done.
    pass.gate.settled().await;
    let stages_first = stages_now();
    for (index, (_, stage)) in STAGES.iter().enumerate() {
        let took = stages_first[index].0 - stages_before[index].0;
        println!("{name}_first_sum_{stage}\t{}", ms(took));
    }
    if let (Some(before), Some(now)) = (rss_before, memory_kib("VmRSS")) {
        println!("rss_first_rise_kib\t{}", now.saturating_sub(before));
    }
    let (mut tiles, mut took, mut longest, mut screens) = (0, Duration::ZERO, Duration::ZERO, 0);
    let mut missing = first.missing;
    for start in (VISIBLE..keys.len()).step_by(VISIBLE) {
        let shown = screen(pass, cache, &keys[start..(start + ASKED).min(keys.len())]).await;
        tiles += shown.loaded;
        took += shown.all;
        longest = longest.max(shown.all);
        missing += shown.missing;
        screens += 1;
    }
    let rate = tiles as f64 / took.as_secs_f64().max(f64::MIN_POSITIVE);
    println!("{name}_scroll_tiles_per_s\t{rate:.1}");
    println!("{name}_scroll_screen_max\t{}", ms(longest));
    println!("{name}_scroll_screens\t{screens}");
    pass.gate.settled().await;
    let stages_after = stages_now();
    for (index, (_, stage)) in STAGES.iter().enumerate() {
        let took = stages_after[index].0 - stages_before[index].0;
        let times = (stages_after[index].1 - stages_before[index].1).max(1);
        let each = took.as_secs_f64() * 1e6 / times as f64;
        println!("{name}_tile_{stage}_us\t{each:.1}");
    }
    assert_eq!(missing, 0, "{name}: {missing} photos got no tile");
}

fn ms(took: Duration) -> String {
    format!("{:.1}", took.as_secs_f64() * 1000.0)
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "a measurement of minutes: scripts/perf.sh --thumbnails"]
async fn a_folder_of_photos_loads_its_tiles() {
    let temporary = tempfile::tempdir().expect("tempdir");
    let work = std::env::var_os("RC_PERF_THUMBS_DIR")
        .map_or_else(|| temporary.path().to_path_buf(), PathBuf::from);
    let files = setting("RC_PERF_THUMBS_FILES", 2000);
    let side = u32::try_from(setting("RC_PERF_THUMBS_SIDE", 6000)).expect("a side");
    let dir = work.join("photos");
    let bytes = photos(&dir, files, side);
    println!("thumbs_files\t{files}");
    println!("thumbs_photo_side\t{side}");
    println!(
        "thumbs_photo_mib\t{:.2}",
        bytes as f64 / files as f64 / f64::from(1 << 20)
    );

    let tiles_dir = work.join("tiles");
    if tiles_dir.exists() {
        std::fs::remove_dir_all(&tiles_dir).expect("a new disk cache");
    }
    let settings = ThumbSettings::default();
    let place = VfsPath::local(&dir);
    let mut entries = LocalFs::new().list(&dir).await.expect("list");
    entries.sort_by(|a, b| a.name.cmp(&b.name));
    let keys: Vec<ThumbKey> = entries
        .iter()
        .filter(|entry| key::source(entry, &place, &settings) == Some(Source::Picture))
        .map(|entry| ThumbKey::of(entry, &place, settings.size))
        .collect();
    assert_eq!(keys.len(), files, "every photo gets a tile");
    let engine = Engine::open(place.clone(), place).await.expect("engine");
    let pass = Pass {
        engine,
        disk: Some(DiskCache::at(&tiles_dir)),
        disk_limit: settings.cache_bytes(),
        wanted: Wanted::default(),
        gate: Arc::new(Gate::new(setting(
            "RC_PERF_THUMBS_AT_ONCE",
            gate::at_once(),
        ))),
    };

    // Everything made and listed: the growth counts from here (`clear_refs` starts the peak
    // over, Linux 4.0 on).
    println!("thumbs_at_once\t{}", pass.gate.at_once());
    let before = memory_kib("VmRSS");
    let parts_before = (memory_kib("RssAnon"), memory_kib("RssFile"));
    let _ = std::fs::write("/proc/self/clear_refs", "5");
    let mut cache = TileCache::new(MEMORY_BYTES);
    run_pass(&pass, &mut cache, &keys, "thumbs", before).await;
    println!(
        "thumbs_cache_mib\t{:.1}",
        cache.held() as f64 / f64::from(1 << 20)
    );
    if let (Some(before), Some(after), Some(peak)) =
        (before, memory_kib("VmRSS"), memory_kib("VmHWM"))
    {
        println!("rss_before_kib\t{before}");
        println!("rss_after_kib\t{after}");
        println!("rss_rise_kib\t{}", after.saturating_sub(before));
        println!("rss_peak_rise_kib\t{}", peak.saturating_sub(before));
    }
    if let ((Some(anon), Some(file)), Some(anon_now), Some(file_now)) =
        (parts_before, memory_kib("RssAnon"), memory_kib("RssFile"))
    {
        println!("rss_anon_rise_kib\t{}", anon_now.saturating_sub(anon));
        println!("rss_file_rise_kib\t{}", file_now.saturating_sub(file));
    }

    // The window's own share of a frame: the tiles of the last screen looked up and marked shown.
    let last = &keys[keys.len().saturating_sub(VISIBLE)..];
    let rounds = 1000_u32;
    let started = Instant::now();
    for _ in 0..rounds {
        for key in last {
            cache.want(key);
            std::hint::black_box(cache.get(key));
        }
    }
    let frame = started.elapsed() / rounds;
    println!("thumbs_frame_cache_us\t{:.1}", frame.as_secs_f64() * 1e6);

    // The tiles let go: what is left of the rise is not theirs.
    drop(cache);
    if let (Some(before), Some(now)) = (before, memory_kib("VmRSS")) {
        println!("rss_dropped_rise_kib\t{}", now.saturating_sub(before));
    }

    // A restart: the tiles' cache new, the disk cache the first pass filled.
    let mut restarted = TileCache::new(MEMORY_BYTES);
    run_pass(&pass, &mut restarted, &keys, "thumbs_disk", None).await;
    println!(
        "thumbs_disk_mib\t{:.1}",
        DiskCache::at(&tiles_dir).size() as f64 / f64::from(1 << 20)
    );
}
