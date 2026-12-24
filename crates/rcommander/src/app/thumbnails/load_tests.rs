//! A call that may hang (RC-110-29): given up after its time, counted until it returns, and not
//! started past the most that may hang. A new tile comes back before its write to the disk
//! cache, which keeps the load's turn (RC-120-48).

use std::{
    collections::HashMap,
    io::Cursor,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
    time::Duration,
};

use ::image::{ImageFormat, Rgba, RgbaImage};
use rc_engine::{Engine, VfsPath};

use super::{Gate, Job, Loaded, Rank, Wanted, load, within};
use crate::app::thumbnails::{
    disk::DiskCache,
    key::{Source, ThumbKey},
};

/// A folder with the picture `a.png` of 300 by 150 pixels, and the picture's key at 96 pixels.
fn picture(root: &std::path::Path) -> (VfsPath, ThumbKey) {
    let photos = root.join("photos");
    std::fs::create_dir(&photos).expect("folder");
    let image = RgbaImage::from_pixel(300, 150, Rgba([20, 120, 220, 255]));
    let mut bytes = Vec::new();
    image
        .write_to(&mut Cursor::new(&mut bytes), ImageFormat::Png)
        .expect("encode");
    std::fs::write(photos.join("a.png"), &bytes).expect("written");
    let place = VfsPath::local(&photos);
    let key = ThumbKey {
        path: place.join("a.png"),
        size: bytes.len() as u64,
        modified: None,
        tile: 96,
    };
    (place, key)
}

#[tokio::test]
async fn a_new_tile_comes_back_before_its_write_which_keeps_the_turn() {
    let root = tempfile::tempdir().expect("temp dir");
    let (place, key) = picture(root.path());
    let engine = Engine::open(place.clone(), place).await.expect("engine");
    let disk = DiskCache::at(root.path().join("tiles"));
    let wanted = Wanted::default();
    wanted.set(HashMap::from([(key.clone(), Rank::Shown)]));
    let gate = Arc::new(Gate::new(1));
    let job = Job {
        key: key.clone(),
        source: Source::Picture,
        engine,
        disk: Some(disk.clone()),
        disk_limit: u64::MAX,
        wanted,
        gate: Arc::clone(&gate),
    };
    let loaded = load(job).await;
    assert!(matches!(loaded, Loaded::Tile(_, bytes) if bytes == 96 * 48 * 4));
    // The one turn is free again only when the write is done.
    gate.settled().await;
    assert!(disk.read(&key).is_some(), "kept on disk");
}

/// Until `running` is `count`, at most two seconds.
async fn until(running: &AtomicUsize, count: usize) {
    for _ in 0..200 {
        if running.load(Ordering::Relaxed) == count {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("the count did not come to {count}");
}

#[tokio::test]
async fn a_call_that_hangs_is_given_up_and_counted_until_it_returns() {
    static RUNNING: AtomicUsize = AtomicUsize::new(0);
    // The call hangs until the test drops `release`: given up before that, it was not waited for.
    let (release, held) = mpsc::channel::<()>();
    let call = within(Duration::from_millis(20), &RUNNING, 1, move || {
        let _ = held.recv();
        Some(1)
    });
    let hung = tokio::time::timeout(Duration::from_secs(30), call)
        .await
        .expect("not waited for");
    assert_eq!(hung, None, "given up");
    assert_eq!(RUNNING.load(Ordering::Relaxed), 1, "its thread still runs");
    let refused = within(Duration::from_secs(5), &RUNNING, 1, || Some(2)).await;
    assert_eq!(refused, None, "no further call while the most hang");
    drop(release);
    until(&RUNNING, 0).await;
    let answered = within(Duration::from_secs(5), &RUNNING, 1, || Some(3)).await;
    assert_eq!(answered, Some(3), "asked again once it came back");
    until(&RUNNING, 0).await;
}
