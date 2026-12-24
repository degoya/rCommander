use std::{path::Path, sync::Arc};

use rc_scan::Reason;
use rc_vfs::{ArchiveFs, ArchiveSettings, Entry, EntryKind, Vfs, VfsError, detect_format};

use super::{OneFile, contents_of, holds_encrypted, not_all_seen, worth_opening};
use crate::{FoundBy, ScanResult};

/// The fixture `name` of the archive backend, held in memory as `/name`.
async fn opened(name: &str) -> Option<ArchiveFs> {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../rc-vfs/tests/fixtures/archives")
        .join(name);
    let bytes = std::fs::read(fixture).expect("the fixture");
    let path = Path::new("/").join(name);
    let held: Arc<dyn Vfs> = Arc::new(OneFile::new(&path, Arc::new(bytes)));
    let format = detect_format(&held, &path).await.expect("read")?;
    let settings = ArchiveSettings::default();
    Some(ArchiveFs::new(held, path, format, settings))
}

#[tokio::test]
async fn an_encrypted_entry_is_known_from_the_bytes_in_memory() {
    for name in [
        "encrypted-aes.zip",
        "encrypted-zipcrypto.zip",
        "encrypted.7z",
    ] {
        let fs = opened(name).await.expect("an archive");
        assert!(holds_encrypted(&fs).await.expect("listed"), "{name}");
    }
    for name in ["tree.zip", "tree.7z", "zip64.zip"] {
        let fs = opened(name).await.expect("an archive");
        assert!(!holds_encrypted(&fs).await.expect("listed"), "{name}");
    }
    let hidden = opened("encrypted-header.7z").await.expect("an archive");
    assert!(matches!(
        holds_encrypted(&hidden).await,
        Err(VfsError::PasswordRequired { .. })
    ));
    assert!(opened("not-a-zip.zip").await.is_none());
}

#[tokio::test]
async fn every_entry_is_known_with_the_unsafe_ones_under_a_name_inside() {
    let fs = opened("unsafe.zip").await.expect("an archive");
    let contents = contents_of(&fs, (7, 1024)).await.expect("listed");
    assert!(!contents.encrypted);
    // Seven files and a link; `../safe.txt` stands behind `safe.txt` and is counted.
    let entries = &contents.entries;
    assert_eq!((entries.len(), contents.left_out), (8, 1));
    for entry in entries {
        assert_eq!(entry.unit, 7);
        assert!(entry.path.starts_with("/"), "{:?}", entry.path);
        assert!(!entry.path.to_string_lossy().contains(".."));
    }
    let links = entries
        .iter()
        .filter(|entry| matches!(entry.entry.kind, EntryKind::Symlink { .. }));
    assert_eq!(links.count(), 1);
}

#[tokio::test]
async fn what_is_over_the_limit_is_not_among_the_reads() {
    let fs = opened("tree.zip").await.expect("an archive");
    let all = contents_of(&fs, (0, 1 << 20)).await.expect("listed");
    let small = contents_of(&fs, (0, 100)).await.expect("listed");
    assert_eq!(all.walk.len(), all.entries.len());
    let left = all.walk.len() - small.walk.len();
    assert_eq!(left, 2, "3000 and 1024 bytes");
}

#[test]
fn only_a_file_that_is_still_there_is_looked_into() {
    let file = Entry::new("a.zip", EntryKind::File);
    let found = |by| ScanResult::Found { name: None, by };
    for result in [
        ScanResult::Clear,
        Reason::TooLarge.into(),
        Reason::Encrypted.into(),
        found(FoundBy::Scanner),
    ] {
        assert!(worth_opening(&file, &result), "{result:?}");
    }
    for result in [
        Reason::KeptFromAgents.into(),
        Reason::Vanished.into(),
        Reason::CloudOnly.into(),
        found(FoundBy::ReadBlocked),
        found(FoundBy::Removed),
    ] {
        assert!(!worth_opening(&file, &result), "{result:?}");
    }
    let folder = Entry::new("a", EntryKind::Dir);
    assert!(!worth_opening(&folder, &ScanResult::Clear));
}

#[test]
fn a_list_that_cannot_be_read_is_never_no_finding_and_takes_no_finding_away() {
    let path = "/a.zip".into();
    let failed = Err(VfsError::ArchiveLimit {
        path,
        limit: "entries",
    });
    let limit = ScanResult::from(Reason::TooLarge);
    assert_eq!(not_all_seen(ScanResult::Clear, &failed), limit);
    let found = ScanResult::Found {
        name: None,
        by: FoundBy::Scanner,
    };
    assert_eq!(not_all_seen(found.clone(), &failed), found);
    assert_eq!(
        not_all_seen(ScanResult::Clear, &Ok(None)),
        ScanResult::Clear
    );
}

#[tokio::test]
async fn a_file_in_memory_is_only_itself() {
    let fs = OneFile::new(Path::new("/a.txt"), Arc::new(b"text".to_vec()));
    let there = Vfs::stat(&fs, Path::new("/a.txt")).await.expect("there");
    assert_eq!((there.size, there.name.as_str()), (4, "a.txt"));
    assert!(Vfs::open_read(&fs, Path::new("/b.txt")).await.is_err());
    assert!(Vfs::remove_file(&fs, Path::new("/a.txt")).await.is_err());
}
