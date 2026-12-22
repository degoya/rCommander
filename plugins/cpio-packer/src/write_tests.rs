use super::{New, Writer, delete};
use crate::{
    BROKEN, HARD_LINKS, MORE_DATA, NAME, TOO_LARGE,
    read::{extract, index},
    test_support::{Bytes, Raw, Written, archive},
    types::{Failure, FailureKind},
};

fn file(name: &str, size: u64) -> New<'_> {
    New {
        name,
        folder: false,
        size,
        modified: 1_763_546_400,
        readonly: false,
    }
}

fn folder(name: &str) -> New<'_> {
    New {
        folder: true,
        ..file(name, 0)
    }
}

/// `base` - nothing: a new archive - with `files` added.
fn add(base: Option<&[u8]>, files: &[(New<'_>, &[u8])]) -> Result<Vec<u8>, Failure> {
    let mut out = Written::default();
    let mut writer = match base {
        Some(base) => Writer::onto(&mut Bytes::of(base), &mut out)?,
        None => Writer::new(&mut out),
    };
    for (new, contents) in files {
        let mut contents = Bytes::of(contents);
        writer.add(new, (!new.folder).then_some(&mut contents))?;
    }
    writer.finish()?;
    Ok(out.bytes)
}

fn without(base: &[u8], indices: &[u64]) -> Result<Vec<u8>, Failure> {
    let mut out = Written::default();
    delete(&mut Bytes::of(base), &mut out, indices)?;
    Ok(out.bytes)
}

/// Name and contents of every entry.
fn all(bytes: &[u8]) -> Vec<(String, Vec<u8>)> {
    let mut src = Bytes::of(bytes);
    let index = index(&mut src).expect("an archive");
    index
        .members
        .iter()
        .map(|member| {
            let mut out = Written::default();
            extract(&mut src, member, &mut &mut out).expect("its contents");
            (member.name.clone(), out.bytes)
        })
        .collect()
}

fn entries(list: &[(&str, &[u8])]) -> Vec<(String, Vec<u8>)> {
    list.iter()
        .map(|(name, bytes)| ((*name).to_owned(), bytes.to_vec()))
        .collect()
}

#[test]
fn a_new_archive_reads_back() {
    // Larger than one window, and a length for every padding.
    let big: Vec<u8> = (0..1_500_001_u32).map(|n| (n % 251) as u8).collect();
    let files: [(New<'_>, &[u8]); 6] = [
        (folder("d"), b""),
        (file("d/a", 1), b"a"),
        (file("d/ab", 2), b"ab"),
        (file("d/abc", 3), b"abc"),
        (file("d/none", 0), b""),
        (file("d/big", big.len() as u64), &big),
    ];
    let bytes = add(None, &files).expect("packed");
    assert_eq!(bytes.len() % 512, 0);
    let wanted = entries(&[
        ("d", b""),
        ("d/a", b"a"),
        ("d/ab", b"ab"),
        ("d/abc", b"abc"),
        ("d/none", b""),
        ("d/big", &big),
    ]);
    assert!(all(&bytes) == wanted);
    // Byte for byte what a header of the format says, written by hand.
    let one = add(None, &[(file("a.txt", 5), b"hello")]).expect("packed");
    let header = [
        "070701",
        "00000001",
        "000081a4",
        "00000000",
        "00000000",
        "00000001",
        "691d9520",
        "00000005",
        "00000000",
        "00000000",
        "00000000",
        "00000000",
        "00000006",
        "00000000",
        "a.txt\0",
        "hello\0\0\0",
    ]
    .concat();
    assert_eq!(&one[..header.len()], header.as_bytes());
}

#[test]
fn an_empty_archive_is_a_trailer() {
    let bytes = add(None, &[]).expect("packed");
    assert_eq!(bytes.len(), 512);
    assert!(all(&bytes).is_empty());
}

#[test]
fn adding_keeps_every_byte_that_was_there() {
    let kept = [Raw::folder("."), Raw::file("./old", b"old one")];
    let base = archive(&kept);
    let bytes = add(Some(&base), &[(file("new", 3), b"new")]).expect("added");
    let stored: Vec<u8> = kept.iter().flat_map(Raw::bytes).collect();
    assert_eq!(&bytes[..stored.len()], stored);
    assert_eq!(
        all(&bytes),
        entries(&[("old", b"old one"), ("new", b"new")])
    );
    // A file number of its own: no hard link of an old entry.
    let index = index(&mut Bytes::of(&bytes)).expect("an archive");
    assert_eq!(index.last_number, 8);
}

/// An archive with checksums gets entries with checksums, whose sums `extract` holds them to.
#[test]
fn adding_keeps_the_format_with_checksums() {
    let base = archive(&[Raw {
        magic: "070702",
        sum: 97,
        ..Raw::file("a", b"a")
    }]);
    let bytes = add(Some(&base), &[(folder("d"), b""), (file("d/z", 3), b"zzz")]).expect("added");
    assert!(index(&mut Bytes::of(&bytes)).expect("an archive").summed);
    assert_eq!(
        all(&bytes),
        entries(&[("a", b"a"), ("d", b""), ("d/z", b"zzz")])
    );
    let mut damaged = bytes.clone();
    let at = bytes
        .windows(3)
        .position(|window| window == b"zzz")
        .expect("the contents");
    damaged[at] = b'y';
    let mut src = Bytes::of(&damaged);
    let index = index(&mut src).expect("an archive");
    let mut out = Written::default();
    assert!(extract(&mut src, &index.members[2], &mut &mut out).is_err());
}

#[test]
fn deleting_goes_by_the_index() {
    let base = archive(&[
        Raw::folder("."),
        Raw::file("same", b"first"),
        Raw::file("same", b"second"),
        Raw::file("last", b"3"),
    ]);
    let bytes = without(&base, &[0]).expect("deleted");
    assert_eq!(all(&bytes), entries(&[("same", b"second"), ("last", b"3")]));
    // The root the listing leaves out stays in the file.
    let root = Raw::folder(".").bytes();
    assert_eq!(&bytes[..root.len()], root);
    let bytes = without(&base, &[2, 0, 1]).expect("deleted");
    assert!(all(&bytes).is_empty());
    assert_eq!(without(&base, &[3]), Err(Failure::bad(BROKEN)));
    assert_eq!(without(&base, &[u64::MAX]), Err(Failure::bad(BROKEN)));
}

#[test]
fn contents_a_hard_link_needs_are_not_deleted() {
    let shared = |name, data| Raw {
        links: 2,
        ..Raw::file(name, data)
    };
    let base = archive(&[shared("one", b""), shared("two", b"both")]);
    assert_eq!(without(&base, &[1]), Err(Failure::refused(HARD_LINKS)));
    let bytes = without(&base, &[0]).expect("the link without contents");
    assert_eq!(all(&bytes), entries(&[("two", b"both")]));
    assert!(all(&without(&base, &[0, 1]).expect("both")).is_empty());
}

/// An initial RAM disk: a second archive, often compressed, behind the first.
#[test]
fn an_archive_something_follows_is_not_changed() {
    let mut base = archive(&[Raw::file("a", b"a")]);
    base.extend(b"\0\0\0\0\x1f\x8b");
    assert_eq!(all(&base).len(), 1, "but it is read");
    assert_eq!(without(&base, &[0]), Err(Failure::refused(MORE_DATA)));
    assert_eq!(add(Some(&base), &[]), Err(Failure::refused(MORE_DATA)));
}

#[test]
fn what_the_format_cannot_hold_is_refused() {
    let long = "x".repeat(4096);
    for name in ["", "TRAILER!!!", "a\0b", long.as_str()] {
        assert_eq!(
            add(None, &[(file(name, 0), b"")]),
            Err(Failure::bad(NAME)),
            "{name:?}"
        );
    }
    let huge = file("huge", 1 << 32);
    assert_eq!(add(None, &[(huge, b"")]), Err(Failure::bad(TOO_LARGE)));
    // Contents that end early are no entry.
    assert_eq!(
        add(None, &[(file("short", 5), b"abc")]),
        Err(Failure::bad(BROKEN))
    );
}

#[test]
fn a_full_target_and_a_cancel_end_the_call() {
    let mut out = Written {
        limit: Some(200),
        ..Written::default()
    };
    let mut writer = Writer::new(&mut out);
    let mut contents = Bytes::of(&[1; 500]);
    let full = writer.add(&file("a", 500), Some(&mut contents));
    assert_eq!(full, Err(Failure::of(FailureKind::Io)));
    let mut out = Written::default();
    let mut writer = Writer::new(&mut out);
    contents.stopped = true;
    let stopped = writer.add(&file("a", 500), Some(&mut contents));
    assert_eq!(stopped, Err(Failure::of(FailureKind::Cancelled)));
}
