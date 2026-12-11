//! The measurement of the thumbnails view (RC-100-89, `scripts/perf.sh --thumbnails`): a folder
//! of large JPEGs loaded as the grid loads it, without the window. It stands in for the job's
//! "a folder of 2 000 JPEGs shows its visible tiles in under 1 s, scrolling keeps 30 frames a
//! second, the memory grows by at most 64 MiB" and for `docs/performance.md`'s folder of 5 000
//! photos.
//!
//! What runs is the window's own path from the listing on: the keys (`key.rs`), the loads two at
//! a time behind one gate with the screen's tiles as the wanted ones (`load.rs`: read whole
//! through the engine, decoded off the thread - a JPEG at a fraction of its size, `jpeg.rs` -,
//! written to the disk cache), and the 64 MiB cache of tiles (`cache.rs`). A screen is a
//! half-width panel on a 1920 x 1080 screen at the default 96-pixel tile: [`COLUMNS`] by
//! [`ROWS`] tiles shown and one row more asked for, as `asked_rows` does. Not measured: the
//! drawing of the tiles and the widget tree - the window's frame rate; what the window's own
//! thread does for the tiles per frame is `thumbs_frame_cache_us`, the cache's lookups of one
//! screen.
//!
//! Two passes, both with the disk cache on as the settings have it by default: the first on a
//! new disk cache, the second with a new cache of tiles on the disk cache the first filled - a
//! restart. Each loads the first screen, then pages through the whole folder a screen at a time,
//! each screen loaded before the next. The photos are [`DISTINCT`] encoded ones under every
//! name, so their bytes come from the page cache; a cold disk adds its reading.
//!
//! Environment: `RC_PERF_THUMBS_DIR` the work folder (default a temporary one; the photos in
//! `photos/` stay for the next run, the disk cache in `tiles/` is made new),
//! `RC_PERF_THUMBS_FILES` (2000), `RC_PERF_THUMBS_SIDE` the photos' longer side (6000: 6000 x
//! 4000, 24 MP, without an EXIF thumbnail, so each is decoded at an eighth of its sides). It
//! prints `<name>\t<value>` lines: `thumbs_*` in ms unless named otherwise, `rss_*` in KiB
//! (Linux).

use std::{
    collections::HashSet,
    io::Cursor,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

use ::image::{ImageFormat as Codec, Rgb, RgbImage};
use iced::widget::image::Handle;
use rc_engine::{Engine, VfsPath};
use rc_vfs::{LocalFs, Vfs as _};
use tokio::{sync::Semaphore, task::JoinSet};

use super::{AT_ONCE, Job, Loaded, Wanted, load};
use crate::app::thumbnails::{
    ThumbSettings,
    cache::{MEMORY_BYTES, TileCache},
    disk::DiskCache,
    key::{self, Source, ThumbKey},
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
    gate: Arc<Semaphore>,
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
    pass.wanted
        .set(keys.iter().cloned().collect::<HashSet<_>>());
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

/// The first screen, then the folder a screen at a time; prints the pass's lines as `name_*`.
async fn run_pass(pass: &Pass, cache: &mut TileCache<Handle>, keys: &[ThumbKey], name: &str) {
    let first = screen(pass, cache, &keys[..ASKED.min(keys.len())]).await;
    println!("{name}_first_visible\t{}", ms(first.visible));
    println!("{name}_first_asked\t{}", ms(first.all));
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
        gate: Arc::new(Semaphore::new(AT_ONCE)),
    };

    // Everything made and listed: the growth counts from here (`clear_refs` starts the peak
    // over, Linux 4.0 on).
    let before = memory_kib("VmRSS");
    let _ = std::fs::write("/proc/self/clear_refs", "5");
    let mut cache = TileCache::new(MEMORY_BYTES);
    run_pass(&pass, &mut cache, &keys, "thumbs").await;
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

    // A restart: the tiles' cache new, the disk cache the first pass filled.
    let mut restarted = TileCache::new(MEMORY_BYTES);
    run_pass(&pass, &mut restarted, &keys, "thumbs_disk").await;
    println!(
        "thumbs_disk_mib\t{:.1}",
        DiskCache::at(&tiles_dir).size() as f64 / f64::from(1 << 20)
    );
}
