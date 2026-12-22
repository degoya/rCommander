use super::{Index, Kind, extract, index};
use crate::{
    BROKEN, CHECKSUM, NOT_NEWC,
    test_support::{Bytes, Raw, Written, archive},
    types::{Failure, FailureKind},
};

/// An entry `a.txt` and the trailer, field by field as the format describes them: typed in, so
/// reader and writer are not only held to each other.
const FIXTURE: &[u8] = b"070701\
    0000002A\
    000081A4\
    000003E8\
    000003E8\
    00000001\
    691D9560\
    00000005\
    00000008\
    00000001\
    00000000\
    00000000\
    00000006\
    00000000\
    a.txt\0\
    hello\0\0\0\
    070701\
    00000000\
    00000000\
    00000000\
    00000000\
    00000001\
    00000000\
    00000000\
    00000000\
    00000000\
    00000000\
    00000000\
    0000000B\
    00000000\
    TRAILER!!!\0\0\0\0";

fn read(bytes: &[u8]) -> Result<Index, Failure> {
    index(&mut Bytes::of(bytes))
}

fn contents(bytes: &[u8], position: usize) -> Result<Vec<u8>, Failure> {
    let mut src = Bytes::of(bytes);
    let index = index(&mut src)?;
    let mut out = Written::default();
    extract(&mut src, &index.members[position], &mut &mut out)?;
    Ok(out.bytes)
}

#[test]
fn a_typed_in_archive_reads() {
    let read = read(FIXTURE).expect("an archive");
    assert_eq!(read.members.len(), 1);
    let member = &read.members[0];
    assert_eq!((member.name.as_str(), member.kind), ("a.txt", Kind::File));
    assert_eq!(member.data, (116, 5));
    assert_eq!(member.modified, 0x691D_9560);
    assert!(!member.readonly);
    assert_eq!(read.last_number, 0x2A);
    assert_eq!(read.trailer, (124, FIXTURE.len() as u64));
    assert_eq!(contents(FIXTURE, 0).expect("hello"), b"hello");
}

#[test]
fn folders_links_and_devices_are_told_apart() {
    let link = Raw {
        mode: 0o120_777,
        ..Raw::file("dir/link", b"b.txt")
    };
    let device = Raw {
        mode: 0o020_600,
        ..Raw::file("dev", b"")
    };
    let locked = Raw {
        mode: 0o100_444,
        ..Raw::file("./dir/b.txt", b"b")
    };
    let bytes = archive(&[Raw::folder("."), Raw::folder("./dir"), locked, link, device]);
    let read = read(&bytes).expect("an archive");
    let seen: Vec<(&str, Kind)> = read
        .members
        .iter()
        .map(|member| (member.name.as_str(), member.kind))
        .collect();
    // The archive's own root is no entry.
    assert_eq!(
        seen,
        [
            ("dir", Kind::Folder),
            ("dir/b.txt", Kind::File),
            ("dir/link", Kind::Link),
            ("dev", Kind::Special),
        ]
    );
    assert!(read.members[1].readonly);
    assert_eq!(read.members[1].folder_and_name(), ("dir", "b.txt"));
    assert_eq!(read.members[0].folder_and_name(), ("", "dir"));
}

/// Names that climb out go to rCommander as they are: it refuses them as those of a zip.
#[test]
fn a_hostile_name_is_not_made_harmless_looking() {
    let bytes = archive(&[
        Raw::file("/etc/x", b""),
        Raw::file("/x", b""),
        Raw::file("../x", b""),
    ]);
    let read = read(&bytes).expect("an archive");
    let split: Vec<(&str, &str)> = read
        .members
        .iter()
        .map(super::Member::folder_and_name)
        .collect();
    assert_eq!(split, [("/etc", "x"), ("/", "x"), ("..", "x")]);
}

#[test]
fn hard_links_have_the_contents_they_share() {
    let shared = |name, data| Raw {
        links: 2,
        ..Raw::file(name, data)
    };
    let alone = Raw {
        number: 8,
        ..shared("alone", b"")
    };
    let bytes = archive(&[shared("one", b""), shared("two", b"both"), alone]);
    assert_eq!(contents(&bytes, 0).expect("one"), b"both");
    assert_eq!(contents(&bytes, 1).expect("two"), b"both");
    assert_eq!(contents(&bytes, 2).expect("alone"), b"");
    let read = read(&bytes).expect("an archive");
    assert_eq!(read.members[0].shares, Some(1));
    assert_eq!(read.members[1].shares, None);
}

#[test]
fn the_format_with_checksums_is_checked() {
    let summed = |sum| Raw {
        magic: "070702",
        sum,
        ..Raw::file("a", b"abc")
    };
    let right = archive(&[summed(97 + 98 + 99)]);
    assert!(read(&right).expect("an archive").summed);
    assert_eq!(contents(&right, 0).expect("abc"), b"abc");
    let wrong = archive(&[summed(1)]);
    assert_eq!(contents(&wrong, 0), Err(Failure::bad(CHECKSUM)));
}

#[test]
fn other_files_are_no_archives() {
    for bytes in [
        &b""[..],
        b"0707",
        b"070707000001",
        b"\xc7\x71\0\0",
        b"PK\x03\x04",
    ] {
        assert_eq!(read(bytes), Err(Failure::bad(NOT_NEWC)), "{bytes:?}");
    }
}

/// Every header a file can lie with ends in an answer.
#[test]
fn damaged_archives_are_refused() {
    let good = archive(&[Raw::file("a.txt", b"hello")]);
    let patched = |at: usize, with: &[u8]| {
        let mut bytes = good.clone();
        bytes[at..at + with.len()].copy_from_slice(with);
        bytes
    };
    let name = 6 + 11 * 8;
    let size = 6 + 6 * 8;
    for (case, bytes) in [
        ("a name of no byte", patched(name, b"00000000")),
        ("a name of one NUL", patched(name, b"00000001")),
        ("a name of 4 GiB", patched(name, b"FFFFFFFF")),
        ("a name longer than the file", patched(name, b"00001000")),
        ("a name without its NUL", patched(name, b"00000005")),
        ("contents of 4 GiB", patched(size, b"FFFFFFFF")),
        ("a field that is no number", patched(size, b"0000000G")),
        ("a signed field", patched(size, b"+0000005")),
        ("contents a header short", patched(size, b"00000001")),
        ("no trailer", Raw::file("a.txt", b"hello").bytes()),
        ("half a header", good[..60].to_vec()),
        ("another magic in the middle", patched(124, b"070707")),
        ("a NUL inside the name", patched(111, b"\0")),
    ] {
        assert_eq!(read(&bytes), Err(Failure::bad(BROKEN)), "{case}");
    }
}

#[test]
fn every_cut_archive_ends_in_an_answer() {
    let good = archive(&[Raw::folder("d"), Raw::file("d/a.txt", b"hello")]);
    let whole = Raw::folder("d").bytes().len() + Raw::file("d/a.txt", b"hello").bytes().len();
    for end in 0..whole {
        assert!(read(&good[..end]).is_err(), "cut at {end}");
    }
}

#[test]
fn a_cancel_ends_the_walk() {
    let mut src = Bytes::of(&archive(&[Raw::file("a", b"a")]));
    src.stopped = true;
    assert_eq!(index(&mut src), Err(Failure::of(FailureKind::Cancelled)));
}
