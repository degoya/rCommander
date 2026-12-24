use std::{
    io::Write as _,
    path::{Path, PathBuf},
};

use crate::{
    EntryKind, Vfs, VfsError,
    archive::{
        ArchiveLimits, ArchiveSettings, UnsafeName,
        test_support::{code, list, names, open, open_path, read, temp_file},
    },
};

/// Links are listed with their stored target and never followed; a hard link is shown, not
/// read; names that leave the archive are cleaned and marked as in a zip.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn links_and_escaping_names_in_a_tar() {
    let fs = open("unsafe.tar").await;
    let root = list(&fs, "/").await;
    assert_eq!(
        names(&root),
        [
            "abs-link", "abs.txt", "evil.txt", "hard", "link", "safe.txt"
        ]
    );
    let link = |target: &str| EntryKind::Symlink {
        target: PathBuf::from(target),
        target_kind: None,
    };
    assert_eq!(root[0].kind, link("/etc/shadow"));
    assert_eq!(root[4].kind, link("../../etc/passwd"));
    assert_eq!(root[3].kind, EntryKind::Other);
    for path in ["/link", "/abs-link", "/hard"] {
        assert_eq!(
            code(fs.open_read(Path::new(path)).await),
            "unsupported",
            "{path}"
        );
    }

    let evil = fs
        .stat_detailed(Path::new("/evil.txt"))
        .await
        .expect("evil");
    assert_eq!(evil.info.unsafe_name, Some(UnsafeName::ParentDir));
    let absolute = fs.stat_detailed(Path::new("/abs.txt")).await.expect("abs");
    assert_eq!(absolute.info.unsafe_name, Some(UnsafeName::Absolute));
    assert_eq!(read(&fs, "/evil.txt").await, b"evil\n");
    assert_eq!(read(&fs, "/abs.txt").await, b"abs\n");
}

/// A tar has no index: reading walks to the entry by its position, in a plain tar with seeks and
/// in a compressed one by unpacking, and both find the same bytes.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn every_entry_is_found_again_by_its_position() {
    for name in ["tree.tar", "tree.tar.gz"] {
        let fs = open(name).await;
        assert_eq!(read(&fs, "/conformance/a.txt").await, b"hello", "{name}");
        assert_eq!(read(&fs, "/hello.txt").await, b"hello archive\n", "{name}");
        assert_eq!(read(&fs, "/conformance/b.bin").await, [0; 1024], "{name}");
    }
}

/// RC-080-12 (X6): the set-uid, set-gid and sticky bits a tar stores never reach the listing, so
/// a copy out of the archive keeps only the permission bits, as unpacking does.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn only_the_permission_bits_of_a_mode_are_listed() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("modes.tar");
    let mut builder = tar::Builder::new(Vec::new());
    for (name, mode) in [("plain", 0o644), ("sgid", 0o2750), ("suid", 0o4755)] {
        let mut header = tar::Header::new_gnu();
        header.set_size(1);
        header.set_mode(mode);
        header.set_entry_type(tar::EntryType::Regular);
        builder
            .append_data(&mut header, name, &b"x"[..])
            .expect("append");
    }
    std::fs::write(&path, builder.into_inner().expect("tar")).expect("write");
    let fs = open_path(path, crate::ArchiveSettings::default()).await;
    let modes: Vec<Option<u32>> = list(&fs, "/")
        .await
        .iter()
        .map(|entry| entry.attributes.mode)
        .collect();
    assert_eq!(modes, [Some(0o644), Some(0o750), Some(0o755)]);
}

/// A GNU sparse entry: `stored` bytes of data, read back as `expanded` bytes with zeros in the
/// holes.
fn sparse_tar(expanded: u64, stored: u64) -> Vec<u8> {
    let mut header = tar::Header::new_gnu();
    header.set_path("holes.bin").expect("path");
    header.set_entry_type(tar::EntryType::GNUSparse);
    header.set_mode(0o644);
    header.set_size(stored);
    let gnu = header.as_gnu_mut().expect("gnu");
    gnu.set_real_size(expanded);
    gnu.sparse[0].set_offset(expanded - stored);
    gnu.sparse[0].set_length(stored);
    header.set_cksum();
    let mut bytes = header.as_bytes().to_vec();
    bytes.resize(
        bytes.len() + usize::try_from(stored.div_ceil(512) * 512).expect("small"),
        b'x',
    );
    bytes.resize(bytes.len() + 1024, 0);
    bytes
}

/// A sparse entry counts its stored blocks as packed, so a few KB declaring a gigabyte of holes
/// is over the ratio and never written out; a small one stays readable.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_sparse_bomb_is_over_the_ratio() {
    let (_dir, path) = super::super::test_support::temp_file("bomb.tar", &sparse_tar(1 << 30, 512));
    let fs = open_path(path, crate::archive::ArchiveSettings::default()).await;
    let entry = fs
        .stat_detailed(Path::new("/holes.bin"))
        .await
        .expect("listed");
    assert_eq!(entry.entry.size, 1 << 30);
    assert_eq!(entry.info.packed_size, Some(512));
    assert_eq!(
        code(fs.open_read(Path::new("/holes.bin")).await),
        "archive_limit"
    );

    let (_dir, path) = super::super::test_support::temp_file("small.tar", &sparse_tar(4096, 512));
    let fs = open_path(path, crate::archive::ArchiveSettings::default()).await;
    let read = read(&fs, "/holes.bin").await;
    assert_eq!(read.len(), 4096);
    assert!(read[..3584].iter().all(|byte| *byte == 0));
}

/// `first.bin` with 10,000 bytes, then an entry whose name of 2000 bytes lies in headers of its
/// own (3072 bytes with the entry's own header): a GNU long name, or a PAX record.
fn long_headers(pax: bool) -> Vec<u8> {
    let header = |size: u64| {
        let mut header = tar::Header::new_gnu();
        header.set_size(size);
        header.set_mode(0o644);
        header.set_entry_type(tar::EntryType::Regular);
        header
    };
    let long = "n".repeat(2000);
    let mut builder = tar::Builder::new(Vec::new());
    builder
        .append_data(&mut header(10_000), "first.bin", &[7_u8; 10_000][..])
        .expect("first");
    if pax {
        builder
            .append_pax_extensions([("path", long.as_bytes())])
            .expect("records");
        builder
            .append_data(&mut header(1), "short", &b"x"[..])
            .expect("second");
    } else {
        builder
            .append_data(&mut header(1), &long, &b"x"[..])
            .expect("second");
    }
    builder.into_inner().expect("tar")
}

/// The headers of one entry may take so many bytes and no more, in a plain tar and in a
/// compressed one; the contents before them do not count, whether skipped or read.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_headers_of_an_entry_have_a_limit() {
    let within = |max_header_bytes| ArchiveSettings {
        limits: ArchiveLimits {
            max_header_bytes,
            ..ArchiveLimits::default()
        },
        ..ArchiveSettings::default()
    };
    for pax in [false, true] {
        let plain = long_headers(pax);
        let mut gzip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        gzip.write_all(&plain).expect("compress");
        let packed = gzip.finish().expect("compress");
        for (name, bytes) in [("long.tar", &plain), ("long.tar.gz", &packed)] {
            let (_dir, path) = temp_file(name, bytes);
            let fs = open_path(path.clone(), within(3072)).await;
            let root = list(&fs, "/").await;
            assert_eq!(root.len(), 2, "{name}, pax {pax}");
            assert_eq!(root[1].name.len(), 2000, "{name}, pax {pax}");
            assert_eq!(read(&fs, "/first.bin").await.len(), 10_000);
            let second = format!("/{}", root[1].name);
            assert_eq!(read(&fs, &second).await, b"x", "{name}, pax {pax}");

            let fs = open_path(path, within(3071)).await;
            let refused = fs.list(Path::new("/")).await;
            assert!(
                matches!(
                    &refused,
                    Err(VfsError::ArchiveLimit {
                        limit: "entry headers",
                        ..
                    })
                ),
                "{name}, pax {pax}: {refused:?}"
            );
        }
    }
}

/// A sparse file's holes are not bytes of the tar: they give the next entry's headers no room.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_holes_of_a_sparse_file_give_no_room_for_headers() {
    let mut bytes = sparse_tar(1 << 20, 512);
    bytes.truncate(bytes.len() - 1024);
    bytes.extend_from_slice(&long_headers(false)[512 + 10_240..]);
    let (_dir, path) = temp_file("sparse.tar", &bytes);
    for (max_header_bytes, expected) in [(3072, "ok"), (3071, "archive_limit")] {
        let settings = ArchiveSettings {
            limits: ArchiveLimits {
                max_header_bytes,
                ..ArchiveLimits::default()
            },
            ..ArchiveSettings::default()
        };
        let fs = open_path(path.clone(), settings).await;
        assert_eq!(code(fs.list(Path::new("/")).await), expected);
    }
}
