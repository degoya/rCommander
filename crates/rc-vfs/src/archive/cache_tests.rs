//! The cached listing (RC-120-27): a scan looks at the archive file once, a held look stands for
//! the reads in quick succession, and a changed archive is still seen once the hold ran out.

use std::{
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use async_trait::async_trait;

use crate::{
    Entry, LocalFs, Result, Vfs,
    archive::{
        ArchiveFormat, ArchiveFs, ArchiveSettings,
        test_support::{fixture, list, local, names, read},
    },
};

/// The local disk, counting the looks (`stat`) at a file.
#[derive(Default)]
struct Looks {
    local: LocalFs,
    count: AtomicUsize,
}

impl Looks {
    fn count(&self) -> usize {
        self.count.load(Ordering::SeqCst)
    }
}

#[async_trait]
impl crate::testing::Forward for Looks {
    fn inner(&self) -> &dyn Vfs {
        &self.local
    }

    async fn stat(&self, path: &Path) -> Result<Entry> {
        self.count.fetch_add(1, Ordering::SeqCst);
        self.local.stat(path).await
    }
}

/// A tar.gz on `looks`, a stream format: the wrapper forwards no seekable reads.
fn tar_gz(looks: &Arc<Looks>) -> ArchiveFs {
    let format = ArchiveFormat::Tar {
        compression: Some(crate::archive::Compression::Gzip),
    };
    let outer = Arc::clone(looks) as Arc<dyn Vfs>;
    ArchiveFs::new(
        outer,
        fixture("tree.tar.gz"),
        format,
        ArchiveSettings::default(),
    )
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_scan_looks_once_and_without_a_hold_every_listing_looks_again() {
    let looks = Arc::new(Looks::default());
    let fs = tar_gz(&looks);
    assert!(!list(&fs, "/").await.is_empty());
    assert_eq!(
        looks.count(),
        1,
        "the scan's budget takes the size just looked at"
    );
    list(&fs, "/").await;
    assert_eq!(
        looks.count(),
        2,
        "a panel's archive follows a change at once"
    );
}

/// RC-130-19: the indices of several entries come from one listing, each once, with the state of
/// the archive file that listing was read from.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_indices_of_several_entries_belong_to_one_state() {
    let looks = Arc::new(Looks::default());
    let fs = tar_gz(&looks);
    let (root, hello) = (Path::new("/"), Path::new("/hello.txt"));
    let (both, stamp) = fs.entry_indices(&[hello, root]).await.expect("listed");
    assert_eq!(looks.count(), 1, "one look for both");
    let (all, again) = fs.entry_indices(&[root]).await.expect("listed");
    assert_eq!((both, stamp), (all, again));
    let file = std::fs::metadata(fixture("tree.tar.gz")).expect("the fixture");
    assert_eq!(stamp.size, file.len());
    assert_eq!(stamp.modified, file.modified().ok());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_held_look_stands_for_the_reads_after_it() {
    let looks = Arc::new(Looks::default());
    let fs = tar_gz(&looks).holding_stamp(Duration::from_secs(600));
    list(&fs, "/").await;
    let scanned = looks.count();
    for _ in 0..3 {
        list(&fs, "/").await;
        fs.stat(Path::new("/hello.txt")).await.expect("stat");
    }
    assert_eq!(read(&fs, "/hello.txt").await, b"hello archive\n");
    assert_eq!(looks.count(), scanned, "no look within the hold");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_changed_archive_is_seen_once_the_hold_ran_out() {
    const HOLD: Duration = Duration::from_millis(200);
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("archive.bin");
    std::fs::copy(fixture("cp437.zip"), &path).expect("copy");
    let fs = ArchiveFs::new(
        local(),
        &path,
        ArchiveFormat::Zip,
        ArchiveSettings::default(),
    )
    .holding_stamp(HOLD);
    assert_eq!(names(&list(&fs, "/").await), ["Gr\u{f6}\u{df}e.txt"]);
    std::fs::copy(fixture("zip64.zip"), &path).expect("copy over");
    tokio::time::sleep(HOLD * 2).await;
    assert_eq!(names(&list(&fs, "/").await), ["zip64.txt"]);
}
