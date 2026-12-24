//! A plugin format behind the archive backend (RC-120-40): what a plugin lists is judged by the
//! code that judges a zip's entries, and an entry's stream is held to its listed size.

use std::{
    io,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};

use async_trait::async_trait;
use tokio::io::AsyncReadExt as _;

use super::{
    PluginArchive, PluginEntry, PluginEntryKind, PluginEntryOut, PluginFormat, PluginPackers,
    PluginSlot, detect_format_with,
};
use crate::{
    ArchiveFormat, ArchiveFs, ArchiveLimits, ArchivePassword, ArchiveSettings, EntryKind, LocalFs,
    Result, UnsafeName, Vfs, VfsError,
};

fn file(folder: &str, name: &str, content: &[u8]) -> (PluginEntry, Vec<u8>) {
    (
        PluginEntry {
            folder: folder.to_owned(),
            name: name.to_owned(),
            kind: PluginEntryKind::File,
            size: Some(content.len() as u64),
            packed: None,
            modified: None,
            readonly: false,
            hidden: false,
            encrypted: false,
        },
        content.to_vec(),
    )
}

/// A packer whose archives hold `entries`, whatever the file says; it counts how often it
/// opened one and how often it listed one to its end.
#[derive(Default)]
struct Fake {
    entries: Vec<(PluginEntry, Vec<u8>)>,
    /// The file name it claims.
    claims: Option<&'static str>,
    opened: AtomicUsize,
    passwords: Mutex<Vec<Option<String>>>,
}

struct Opened {
    entries: Vec<(PluginEntry, Vec<u8>)>,
    listed: bool,
}

#[async_trait]
impl PluginArchive for Opened {
    async fn list(&mut self) -> Result<Vec<PluginEntry>> {
        if std::mem::replace(&mut self.listed, true) {
            return Ok(Vec::new());
        }
        Ok(self
            .entries
            .iter()
            .map(|(entry, _)| entry.clone())
            .collect())
    }

    async fn extract(&mut self, index: u64, out: PluginEntryOut) -> Result<()> {
        let (_, content) = &self.entries[index as usize];
        out.write_at(0, content)
            .await
            .map_err(|error| VfsError::from_io(error, Path::new("entry")))
    }
}

#[async_trait]
impl PluginPackers for Fake {
    async fn claims(&self, _outer: &Arc<dyn Vfs>, archive: &Path) -> Result<Option<PluginFormat>> {
        let name = archive.file_name().and_then(|name| name.to_str());
        Ok((name.is_some() && name == self.claims)
            .then(|| PluginFormat::new("fake"))
            .flatten())
    }

    async fn open(
        &self,
        _format: PluginFormat,
        _outer: Arc<dyn Vfs>,
        _archive: &Path,
        password: Option<&ArchivePassword>,
        _limits: &ArchiveLimits,
    ) -> Result<Box<dyn PluginArchive>> {
        self.opened.fetch_add(1, Ordering::Relaxed);
        self.passwords
            .lock()
            .expect("the passwords")
            .push(password.map(|password| password.expose().to_owned()));
        Ok(Box::new(Opened {
            entries: self.entries.clone(),
            listed: false,
        }))
    }
}

struct Bed {
    _dir: tempfile::TempDir,
    path: PathBuf,
    fake: Arc<Fake>,
}

impl Bed {
    fn new(entries: Vec<(PluginEntry, Vec<u8>)>) -> Self {
        let dir = tempfile::tempdir().expect("a folder");
        let path = dir.path().join("data.fake");
        std::fs::write(&path, vec![0x55_u8; 1024]).expect("the archive file");
        Self {
            _dir: dir,
            path,
            fake: Arc::new(Fake {
                entries,
                claims: Some("data.fake"),
                ..Fake::default()
            }),
        }
    }

    fn settings(&self, limits: ArchiveLimits) -> ArchiveSettings {
        let packers: Arc<dyn PluginPackers> = Arc::<Fake>::clone(&self.fake);
        ArchiveSettings {
            limits,
            plugins: PluginSlot(Some(packers)),
            ..ArchiveSettings::default()
        }
    }

    fn fs_within(&self, limits: ArchiveLimits) -> ArchiveFs {
        let format = ArchiveFormat::Plugin {
            format: PluginFormat::new("fake").expect("a format"),
        };
        ArchiveFs::new(
            Arc::new(LocalFs::new()),
            self.path.clone(),
            format,
            self.settings(limits),
        )
    }

    fn fs(&self) -> ArchiveFs {
        self.fs_within(ArchiveLimits::default())
    }
}

async fn read(fs: &ArchiveFs, path: &str) -> io::Result<Vec<u8>> {
    let mut stream = fs
        .open_read(Path::new(path))
        .await
        .map_err(VfsError::into_io)?;
    let mut bytes = Vec::new();
    stream.read_to_end(&mut bytes).await?;
    Ok(bytes)
}

fn limit_of(error: &VfsError) -> Option<&'static str> {
    match error {
        VfsError::ArchiveLimit { limit, .. } => Some(limit),
        _ => None,
    }
}

#[tokio::test]
async fn a_plugins_archive_lists_and_reads_like_a_folder() {
    let bed = Bed::new(vec![
        file("docs", "a.txt", b"hello"),
        file("", "b.bin", b"\x00\x01\x02"),
        file("docs/deep", "empty", b""),
    ]);
    let fs = bed.fs();
    let mut top: Vec<String> = fs
        .list(Path::new("/"))
        .await
        .expect("the root")
        .into_iter()
        .map(|entry| entry.name)
        .collect();
    top.sort();
    assert_eq!(top, ["b.bin", "docs"]);
    let docs = fs.stat(Path::new("/docs")).await.expect("a made-up folder");
    assert_eq!(docs.kind, EntryKind::Dir);
    assert_eq!(read(&fs, "/docs/a.txt").await.expect("read"), b"hello");
    assert_eq!(read(&fs, "/b.bin").await.expect("read"), b"\x00\x01\x02");
    assert_eq!(read(&fs, "/docs/deep/empty").await.expect("read"), b"");
    // The archive stayed open between the reads: opened once, for the listing.
    assert_eq!(bed.fake.opened.load(Ordering::Relaxed), 1);
}

#[tokio::test]
async fn names_that_climb_out_are_cleaned_and_marked_as_a_zips_are() {
    let bed = Bed::new(vec![
        file("../..", "evil.txt", b"x"),
        file("/etc", "passwd", b"x"),
        file("C:/Windows", "win.ini", b"x"),
        file("//server/share", "unc.txt", b"x"),
        file("", "..", b"x"),
    ]);
    let fs = bed.fs();
    for (path, issue) in [
        ("/evil.txt", UnsafeName::ParentDir),
        ("/etc/passwd", UnsafeName::Absolute),
        ("/Windows/win.ini", UnsafeName::DriveLetter),
    ] {
        let item = fs.stat_detailed(Path::new(path)).await.expect(path);
        assert_eq!(item.info.unsafe_name, Some(issue), "{path}");
    }
    // Nothing is listed above the root, under a drive or a server.
    let top: Vec<String> = fs
        .list(Path::new("/"))
        .await
        .expect("the root")
        .into_iter()
        .map(|entry| entry.name)
        .collect();
    assert!(
        top.iter().all(|name| !name.contains("..")
            && !name.contains(':')
            && !name.contains('/')
            && !name.contains('\\')),
        "{top:?}"
    );
}

#[tokio::test]
async fn of_two_entries_on_one_path_one_is_listed() {
    let bed = Bed::new(vec![
        file("", "same.txt", b"first"),
        file("", "same.txt", b"second"),
    ]);
    let fs = bed.fs();
    assert_eq!(fs.list(Path::new("/")).await.expect("the root").len(), 1);
    // The later one wins, as when unpacking; it is read by its own index.
    assert_eq!(read(&fs, "/same.txt").await.expect("read"), b"second");
}

#[tokio::test]
async fn more_entries_than_the_limit_refuse_the_listing() {
    let entries = (0..11)
        .map(|at| file("", &format!("{at}.txt"), b"x"))
        .collect();
    let bed = Bed::new(entries);
    let limits = ArchiveLimits {
        max_entries: 10,
        ..ArchiveLimits::default()
    };
    let refused = bed
        .fs_within(limits)
        .list(Path::new("/"))
        .await
        .expect_err("too many");
    assert_eq!(limit_of(&refused), Some("entry count"));
}

#[tokio::test]
async fn a_path_deeper_than_the_limit_refuses_the_listing() {
    for (max_depth, expected) in [(3, None), (2, Some("path depth"))] {
        let bed = Bed::new(vec![file("a/b", "c.txt", b"x")]);
        let limits = ArchiveLimits {
            max_depth,
            ..ArchiveLimits::default()
        };
        let listed = bed.fs_within(limits).list(Path::new("/")).await;
        assert_eq!(listed.as_ref().err().and_then(limit_of), expected);
        assert_eq!(listed.is_ok(), expected.is_none());
    }
}

#[tokio::test]
async fn sizes_that_add_up_past_the_limit_refuse_the_listing() {
    let mut huge = file("", "huge.bin", b"");
    huge.0.size = Some(1 << 40);
    let bed = Bed::new(vec![huge.clone(), huge]);
    let limits = ArchiveLimits {
        max_unpacked_size: 1 << 40,
        ..ArchiveLimits::default()
    };
    let refused = bed
        .fs_within(limits)
        .list(Path::new("/"))
        .await
        .expect_err("too large");
    assert_eq!(limit_of(&refused), Some("unpacked size"));
}

#[tokio::test]
async fn an_entry_over_the_ratio_is_listed_and_not_read() {
    // A gibibyte said to be packed into one byte.
    let mut bomb = file("", "bomb.bin", b"");
    bomb.0.size = Some(1 << 30);
    bomb.0.packed = Some(1);
    let bed = Bed::new(vec![bomb]);
    let fs = bed.fs();
    assert_eq!(fs.list(Path::new("/")).await.expect("listed").len(), 1);
    let refused = fs
        .open_read(Path::new("/bomb.bin"))
        .await
        .err()
        .expect("refused");
    assert_eq!(limit_of(&refused), Some("compression ratio"));
}

#[tokio::test]
async fn packed_sizes_beyond_the_archive_file_refuse_the_listing() {
    // The archive file holds 1024 bytes; its entries claim to store more.
    let mut first = file("", "a.bin", b"x");
    first.0.packed = Some(1000);
    let mut second = file("", "b.bin", b"x");
    second.0.packed = Some(1000);
    let bed = Bed::new(vec![first, second]);
    let refused = bed
        .fs()
        .list(Path::new("/"))
        .await
        .expect_err("overlapping");
    assert_eq!(limit_of(&refused), Some("overlapping entries"));
}

#[tokio::test]
async fn an_entry_shorter_than_listed_is_an_error_not_a_short_file() {
    let mut short = file("", "short.txt", b"abc");
    short.0.size = Some(10);
    let bed = Bed::new(vec![short]);
    let failed = read(&bed.fs(), "/short.txt").await.expect_err("short");
    assert_eq!(failed.kind(), io::ErrorKind::InvalidData, "{failed}");
}

#[tokio::test]
async fn an_entry_longer_than_listed_is_cut_off_with_an_error() {
    let mut long = file("", "long.txt", b"abcdefghij");
    long.0.size = Some(3);
    let bed = Bed::new(vec![long]);
    assert!(read(&bed.fs(), "/long.txt").await.is_err());
}

#[tokio::test]
async fn a_file_without_a_size_and_a_link_are_listed_and_never_read() {
    let mut unsized_file = file("", "stream", b"abc");
    unsized_file.0.size = None;
    let mut link = file("", "link", b"");
    link.0.kind = PluginEntryKind::Link;
    link.0.size = None;
    let bed = Bed::new(vec![unsized_file, link]);
    let fs = bed.fs();
    assert_eq!(fs.list(Path::new("/")).await.expect("listed").len(), 2);
    for path in ["/stream", "/link"] {
        let refused = fs.open_read(Path::new(path)).await.err().expect(path);
        assert!(matches!(refused, VfsError::Unsupported { .. }), "{refused}");
    }
}

#[tokio::test]
async fn an_encrypted_entry_asks_for_the_password_and_gets_it() {
    let mut secret = file("", "secret.txt", b"hidden");
    secret.0.encrypted = true;
    let bed = Bed::new(vec![secret]);
    let fs = bed.fs();
    let refused = fs
        .open_read(Path::new("/secret.txt"))
        .await
        .err()
        .expect("no password");
    assert!(matches!(refused, VfsError::PasswordRequired { .. }));
    let typed = ArchivePassword::new("pass word".to_owned().into());
    let fs = bed.fs().with_password(typed);
    assert_eq!(read(&fs, "/secret.txt").await.expect("read"), b"hidden");
    let seen = bed.fake.passwords.lock().expect("the passwords").clone();
    assert_eq!(seen.last(), Some(&Some("pass word".to_owned())));
}

#[tokio::test]
async fn without_its_plugin_a_plugin_format_is_not_read() {
    let bed = Bed::new(vec![file("", "a.txt", b"x")]);
    let format = ArchiveFormat::Plugin {
        format: PluginFormat::new("fake").expect("a format"),
    };
    let fs = ArchiveFs::new(
        Arc::new(LocalFs::new()),
        bed.path.clone(),
        format,
        ArchiveSettings::default(),
    );
    let refused = fs.list(Path::new("/")).await.expect_err("no plugin");
    assert!(matches!(refused, VfsError::Unsupported { .. }));
    assert!(
        fs.open_write(Path::new("/x"), crate::WriteMode::Truncate)
            .await
            .is_err()
    );
}

#[tokio::test]
async fn a_built_in_format_is_detected_before_any_plugin_is_asked() {
    let bed = Bed::new(Vec::new());
    let outer: Arc<dyn Vfs> = Arc::new(LocalFs::new());
    let settings = bed.settings(ArchiveLimits::default());
    let claimed = detect_format_with(&outer, &bed.path, &settings)
        .await
        .expect("detected");
    assert!(matches!(claimed, Some(ArchiveFormat::Plugin { format }) if format.as_str() == "fake"));
    // The same name holding a zip is a zip.
    std::fs::write(&bed.path, b"PK\x03\x04 and so on").expect("a zip's start");
    let built_in = detect_format_with(&outer, &bed.path, &settings)
        .await
        .expect("detected");
    assert_eq!(built_in, Some(ArchiveFormat::Zip));
    // And without the plugins nothing claims the file.
    std::fs::write(&bed.path, b"nothing known").expect("a file");
    let none = detect_format_with(&outer, &bed.path, &ArchiveSettings::default())
        .await
        .expect("detected");
    assert_eq!(none, None);
}

#[test]
fn a_format_name_is_what_a_manifest_may_state() {
    for name in ["ar", "cpio", "a_16_letter_name"] {
        let format = PluginFormat::new(name).expect(name);
        assert_eq!(format.as_str(), name);
    }
    for name in ["", "a", "Zip", "a-b", "seventeen_letters", "a b", "\u{e4}r"] {
        assert!(PluginFormat::new(name).is_none(), "{name:?}");
    }
}

#[test]
fn a_plugin_format_goes_through_serde_as_its_name() {
    let format = ArchiveFormat::Plugin {
        format: PluginFormat::new("cpio").expect("a format"),
    };
    let text = serde_json::to_string(&format).expect("serialized");
    assert_eq!(text, r#"{"plugin":{"format":"cpio"}}"#);
    assert_eq!(
        serde_json::from_str::<ArchiveFormat>(&text).expect("read back"),
        format
    );
    assert!(serde_json::from_str::<ArchiveFormat>(r#"{"plugin":{"format":"../x"}}"#).is_err());
}

#[tokio::test]
async fn the_items_of_a_plugins_archive_keep_their_names_and_duplicates() {
    let bed = Bed::new(vec![
        file("../docs", "a.txt", b"first"),
        file("", "same", b"one"),
        file("", "same", b"three"),
    ]);
    let fs = bed.fs();
    let items = fs.plugin_items().await.expect("listed");
    let seen: Vec<(u64, &str, Option<u64>)> = items
        .iter()
        .map(|item| (item.index, item.name.as_str(), item.size))
        .collect();
    assert_eq!(
        seen,
        [
            (0, "../docs/a.txt", Some(5)),
            (1, "same", Some(3)),
            (2, "same", Some(5))
        ]
    );
    let mut stream = fs.read_plugin_item(&items[1]).await.expect("opened");
    let mut bytes = Vec::new();
    stream.read_to_end(&mut bytes).await.expect("read");
    assert_eq!(bytes, b"one", "each is read by its index");
    // Each listing asks a freshly opened store.
    fs.plugin_items().await.expect("listed");
    assert_eq!(bed.fake.opened.load(Ordering::Relaxed), 2);
}
