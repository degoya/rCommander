use super::{BROKEN, LONG_NAMES, MAGIC, NAME, NOT_AR, Writer, extract, header, members, without};
use super::{rfc3339, unix_seconds};
use crate::types::{Failure, Sink, Source};

/// A file in memory.
struct Bytes(Vec<u8>);

impl Source for Bytes {
    fn size(&self) -> u64 {
        self.0.len() as u64
    }

    fn read_at(&mut self, offset: u64, length: u32) -> Result<Vec<u8>, Failure> {
        let start = (offset as usize).min(self.0.len());
        let end = (start + length as usize).min(self.0.len());
        Ok(self.0[start..end].to_vec())
    }

    fn should_stop(&mut self) -> bool {
        false
    }
}

impl Sink for Vec<u8> {
    fn write_at(&mut self, offset: u64, bytes: &[u8]) -> Result<(), Failure> {
        let end = offset as usize + bytes.len();
        if self.len() < end {
            self.resize(end, 0);
        }
        self[offset as usize..end].copy_from_slice(bytes);
        Ok(())
    }
}

/// An archive of `files`, as [`Writer`] writes it.
fn archive(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut writer = Writer::new(Vec::new()).expect("the magic");
    for (name, contents) in files {
        let mut source = Bytes(contents.to_vec());
        writer
            .member(name, contents.len() as u64, 1_763_546_400, &mut source)
            .expect("a member");
    }
    writer.out
}

fn code(failure: &Failure) -> &str {
    failure.code.as_deref().unwrap_or_default()
}

#[test]
fn what_is_packed_is_listed_and_extracted() {
    let bytes = archive(&[("a.txt", b"hello"), ("b.bin", b"\x00\x01")]);
    assert_eq!(&bytes[..8], MAGIC);
    let mut source = Bytes(bytes);
    let listed = members(&mut source).expect("an archive");
    assert_eq!(listed.len(), 2);
    assert_eq!(listed[0].name, "a.txt");
    assert_eq!(listed[0].size, 5);
    assert_eq!(listed[0].modified, Some(1_763_546_400));
    assert_eq!(listed[1].name, "b.bin");
    let mut out = Vec::new();
    extract(&mut source, &listed[0], &mut out).expect("extracted");
    assert_eq!(out, b"hello");
    let mut out = Vec::new();
    extract(&mut source, &listed[1], &mut out).expect("extracted");
    assert_eq!(out, b"\x00\x01");
}

fn names(bytes: &[u8]) -> Vec<String> {
    let listed = members(&mut Bytes(bytes.to_vec())).expect("an archive");
    listed.into_iter().map(|member| member.name).collect()
}

#[test]
fn members_are_deleted_and_added_and_the_others_stay_as_they_are() {
    let old = archive(&[("a", b"abc"), ("b", b"hello"), ("c", b"\x00\x01")]);
    let kept = without(&mut Bytes(old.clone()), Vec::new(), &[1]).expect("deleted");
    assert_eq!(kept.out, archive(&[("a", b"abc"), ("c", b"\x00\x01")]));

    let mut writer = without(&mut Bytes(old.clone()), Vec::new(), &[]).expect("a copy");
    assert_eq!(writer.out, old);
    let mut new = Bytes(b"new".to_vec());
    writer.member("d", 3, 0, &mut new).expect("added");
    assert_eq!(names(&writer.out), ["a", "b", "c", "d"]);

    let refused = without(&mut Bytes(old), Vec::new(), &[3]);
    assert_eq!(refused.err().as_ref().map(code), Some(BROKEN));
}

#[test]
fn an_odd_member_is_padded_to_an_even_length() {
    let bytes = archive(&[("a", b"abc")]);
    assert_eq!(bytes.len(), 8 + 60 + 4);
    assert_eq!(bytes.last(), Some(&b'\n'));
}

#[test]
fn an_archive_without_members_lists_nothing() {
    let listed = members(&mut Bytes(MAGIC.to_vec())).expect("an empty archive");
    assert!(listed.is_empty());
}

#[test]
fn a_file_that_is_no_archive_is_refused() {
    for bytes in [&b""[..], b"PK\x03\x04 a zip"] {
        let refused = members(&mut Bytes(bytes.to_vec())).expect_err("no archive");
        assert_eq!(code(&refused), NOT_AR);
    }
}

#[test]
fn a_member_longer_than_the_file_is_refused() {
    let mut bytes = archive(&[("a.txt", b"hello!")]);
    bytes.truncate(bytes.len() - 3);
    let refused = members(&mut Bytes(bytes)).expect_err("cut off");
    assert_eq!(code(&refused), BROKEN);
}

#[test]
fn the_tables_of_gnu_ar_are_skipped_and_its_long_names_refused() {
    let mut bytes = MAGIC.to_vec();
    bytes.extend_from_slice(
        format!("{:<16}{:<12}{:<6}{:<6}{:<8}{:<10}`\n", "//", 0, 0, 0, 0, 2).as_bytes(),
    );
    bytes.extend_from_slice(b"x\n");
    assert!(
        members(&mut Bytes(bytes.clone()))
            .expect("the table alone")
            .is_empty()
    );
    bytes.extend_from_slice(
        format!("{:<16}{:<12}{:<6}{:<6}{:<8}{:<10}`\n", "/0", 0, 0, 0, 0, 0).as_bytes(),
    );
    let refused = members(&mut Bytes(bytes)).expect_err("a long name");
    assert_eq!(code(&refused), LONG_NAMES);
}

#[test]
fn a_name_no_header_holds_is_not_packed() {
    for name in ["", "docs/a.txt", "a name", "sixteen-letters!", "\u{e4}.txt"] {
        let refused = header(name, 1, 0).expect_err("no such name");
        assert_eq!(code(&refused), NAME, "{name:?}");
        assert_eq!(refused.params, [("name".to_owned(), name.to_owned())]);
    }
    assert_eq!(header("fifteen-letters", 1, 0).expect("fits").len(), 60);
}

#[test]
fn times_go_both_ways() {
    assert_eq!(rfc3339(0), "1970-01-01T00:00:00+00:00");
    assert_eq!(rfc3339(1_763_546_400), "2025-11-19T10:00:00+00:00");
    assert_eq!(rfc3339(951_782_400), "2000-02-29T00:00:00+00:00");
    assert_eq!(
        unix_seconds("2025-11-19T10:00:00+00:00"),
        Some(1_763_546_400)
    );
    assert_eq!(
        unix_seconds("2025-11-19T11:00:00.250+01:00"),
        Some(1_763_546_400)
    );
    assert_eq!(
        unix_seconds("2025-11-19T05:00:00-05:00"),
        Some(1_763_546_400)
    );
    assert_eq!(unix_seconds("2000-02-29T00:00:00Z"), Some(951_782_400));
    assert_eq!(unix_seconds("yesterday"), None);
}
