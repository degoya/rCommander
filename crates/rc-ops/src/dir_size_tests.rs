use std::{
    ops::ControlFlow,
    path::{Path, PathBuf},
};

use rc_vfs::{Entry, LinkKind, LocalFs, MemoryFs, Vfs, VfsError, WriteMode};
use tokio::io::AsyncWriteExt;

use super::{
    Counted, DirUsage, UsageVisitor, count_file, dir_size, dir_size_without, dir_sizes, walk_usage,
};

async fn write(fs: &dyn Vfs, path: &Path, bytes: &[u8]) {
    let mut stream = fs
        .open_write(path, WriteMode::CreateNew)
        .await
        .expect("open");
    stream.write_all(bytes).await.expect("write");
    stream.shutdown().await.expect("shutdown");
}

/// `/tree` with 3 + 4 bytes at the top and 5 in `/tree/sub/deeper`.
async fn tree() -> MemoryFs {
    let fs = MemoryFs::new();
    fs.mkdir(Path::new("/tree/sub/deeper"), true)
        .await
        .expect("mkdir");
    write(&fs, Path::new("/tree/a"), b"abc").await;
    write(&fs, Path::new("/tree/b"), b"abcd").await;
    write(&fs, Path::new("/tree/sub/deeper/c"), b"abcde").await;
    fs
}

#[tokio::test]
async fn a_tree_is_summed_with_its_files_and_folders() {
    let fs = tree().await;
    let usage = dir_size(&fs, Path::new("/tree")).await.expect("count");
    assert_eq!(
        usage,
        DirUsage {
            bytes: 12,
            allocated: None,
            files: 3,
            dirs: 2,
            hard_links: 0,
            unreadable: 0,
        }
    );
}

#[tokio::test]
async fn a_file_counts_itself() {
    let fs = tree().await;
    let usage = dir_size(&fs, Path::new("/tree/b")).await.expect("count");
    assert_eq!((usage.bytes, usage.files, usage.dirs), (4, 1, 0));
}

#[tokio::test]
async fn several_starts_add_up() {
    let fs = tree().await;
    let starts = [Path::new("/tree/a"), Path::new("/tree/sub")];
    let (each, total) = dir_sizes(&fs, &starts).await.expect("count");
    assert_eq!(each.len(), 2);
    assert_eq!((total.bytes, total.files, total.dirs), (8, 2, 1));
}

#[tokio::test]
async fn a_missing_start_fails() {
    let fs = tree().await;
    assert!(matches!(
        dir_size(&fs, Path::new("/nothing")).await,
        Err(VfsError::NotFound { .. })
    ));
}

#[tokio::test]
async fn a_hard_link_is_counted_once() {
    let dir = tempfile::tempdir().expect("tempdir");
    let fs = LocalFs::new();
    let file = dir.path().join("big.bin");
    write(&fs, &file, &[1; 1000]).await;
    fs.mkdir(&dir.path().join("sub"), false)
        .await
        .expect("mkdir");
    fs.create_link(&dir.path().join("sub/again.bin"), &file, LinkKind::Hardlink)
        .await
        .expect("hard link");
    let usage = dir_size(&fs, dir.path()).await.expect("count");
    assert_eq!(usage.bytes, 1000);
    assert_eq!(usage.files, 1);
    assert_eq!(usage.hard_links, 1);
    assert_eq!(usage.dirs, 1);
}

#[tokio::test]
async fn links_are_not_followed() {
    let dir = tempfile::tempdir().expect("tempdir");
    let fs = LocalFs::new();
    let inner = dir.path().join("inner");
    fs.mkdir(&inner, false).await.expect("mkdir");
    write(&fs, &inner.join("f"), &[1; 10]).await;
    // A symbolic link may need a privilege on Windows; without it the count has nothing to skip.
    if fs
        .create_link(&dir.path().join("loop"), dir.path(), LinkKind::Symlink)
        .await
        .is_err()
    {
        return;
    }
    let usage = dir_size(&fs, dir.path()).await.expect("count");
    assert_eq!(usage.bytes, 10);
    assert_eq!(
        (usage.files, usage.dirs),
        (2, 1),
        "the link is an entry, not a folder"
    );
}

#[tokio::test]
async fn what_the_ignore_list_hides_is_not_counted() {
    let fs = tree().await;
    let usage = dir_size_without(&fs, Path::new("/tree"), &|_, entry| entry.name == "sub")
        .await
        .expect("count");
    assert_eq!((usage.bytes, usage.files, usage.dirs), (7, 2, 0));
    let usage = dir_size_without(&fs, Path::new("/tree"), &|dir, entry| {
        dir.ends_with("sub") && entry.name == "deeper"
    })
    .await
    .expect("count");
    assert_eq!((usage.bytes, usage.files, usage.dirs), (7, 2, 1));
}

/// A visitor that notes what it is shown, each folder by its path, and stops after `stop_after`
/// files.
#[derive(Default)]
struct Notes {
    folders: Vec<PathBuf>,
    files: Vec<(PathBuf, Option<Counted>)>,
    stop_after: Option<usize>,
}

impl UsageVisitor for Notes {
    type Folder = PathBuf;

    fn folder(&mut self, _: &PathBuf, _: &Entry, path: &Path) -> ControlFlow<(), PathBuf> {
        self.folders.push(path.to_path_buf());
        ControlFlow::Continue(path.to_path_buf())
    }

    fn file(
        &mut self,
        parent: &PathBuf,
        entry: &Entry,
        counted: Option<Counted>,
    ) -> ControlFlow<()> {
        self.files.push((parent.join(&entry.name), counted));
        if self.stop_after.is_some_and(|stop| self.files.len() >= stop) {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    }
}

#[tokio::test]
async fn the_visitor_sees_every_folder_and_file_with_its_handle() {
    let fs = tree().await;
    let mut notes = Notes::default();
    let walked = walk_usage(&fs, Path::new("/tree"), PathBuf::from("/tree"), &mut notes)
        .await
        .expect("walk");
    assert!(!walked.stopped);
    assert_eq!(
        walked.usage,
        dir_size(&fs, Path::new("/tree")).await.expect("count")
    );
    let mut folders = notes.folders.clone();
    folders.sort();
    assert_eq!(
        folders,
        [
            PathBuf::from("/tree/sub"),
            PathBuf::from("/tree/sub/deeper")
        ]
    );
    let mut files: Vec<(PathBuf, u64)> = notes
        .files
        .iter()
        .map(|(path, counted)| (path.clone(), counted.expect("counted").bytes))
        .collect();
    files.sort();
    assert_eq!(
        files,
        [
            (PathBuf::from("/tree/a"), 3),
            (PathBuf::from("/tree/b"), 4),
            (PathBuf::from("/tree/sub/deeper/c"), 5),
        ]
    );
}

#[tokio::test]
async fn the_visitor_stops_the_walk_with_the_count_so_far() {
    let fs = tree().await;
    let mut notes = Notes {
        stop_after: Some(1),
        ..Notes::default()
    };
    let walked = walk_usage(&fs, Path::new("/tree"), PathBuf::from("/tree"), &mut notes)
        .await
        .expect("walk");
    assert!(walked.stopped);
    assert_eq!(walked.usage.files, 1);
    assert_eq!(notes.files.len(), 1);
}

#[tokio::test]
async fn a_hard_link_reaches_the_visitor_uncounted() {
    let dir = tempfile::tempdir().expect("tempdir");
    let fs = LocalFs::new();
    let file = dir.path().join("big.bin");
    write(&fs, &file, &[1; 100]).await;
    fs.create_link(&dir.path().join("again.bin"), &file, LinkKind::Hardlink)
        .await
        .expect("hard link");
    let mut notes = Notes::default();
    walk_usage(&fs, dir.path(), dir.path().to_path_buf(), &mut notes)
        .await
        .expect("walk");
    let counted = notes.files.iter().filter(|(_, counted)| counted.is_some());
    assert_eq!(counted.count(), 1);
    assert_eq!(notes.files.len(), 2);
}

/// RC-120-26: the sums of a count and over several starts saturate at sizes near `u64::MAX`.
#[test]
fn sums_near_the_top_saturate() {
    let mut usage = DirUsage {
        allocated: Some(0),
        ..DirUsage::default()
    };
    let mut seen = std::collections::HashSet::new();
    let details = rc_vfs::Details {
        allocated: Some(u64::MAX - 1),
        ..rc_vfs::Details::default()
    };
    for size in [u64::MAX - 1, 5] {
        count_file(
            &mut usage,
            &rc_vfs::EntryKind::File,
            size,
            &details,
            &mut seen,
        );
    }
    assert_eq!(
        (usage.bytes, usage.allocated, usage.files),
        (u64::MAX, Some(u64::MAX), 2)
    );
    let mut total = usage;
    total.add(&usage);
    assert_eq!((total.bytes, total.allocated), (u64::MAX, Some(u64::MAX)));
}
