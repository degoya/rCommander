//! The listing parser against UnRAR's technical listings (`tests/fixtures/rar/`). Most are
//! written by hand from UnRAR's documented `lt` layout (`%12s: %s` per line, a blank line between
//! entries) - RAR 5 from Unix, RAR 4 from Windows with CRLF, a solid archive, Unicode names,
//! encrypted entries, a volume set listed with `-v`, and one with translated labels; the
//! `rar5-real-*` ones are recorded from UnRAR 7.12 (RAR 7 writes no RAR 4 any more).

use jiff::civil::date;

use super::{Listed, ListedKind, Parser, parse_listing};

fn fixture(name: &str) -> String {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join("rar")
        .join(name);
    std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

fn named<'a>(entries: &'a [Listed], name: &str) -> &'a Listed {
    entries
        .iter()
        .find(|entry| entry.name == name)
        .unwrap_or_else(|| panic!("{name} is listed: {entries:#?}"))
}

#[test]
fn a_rar5_listing_from_unix_gives_files_folders_and_links() {
    let entries = parse_listing(&fixture("rar5-unix.txt"));
    let names: Vec<&str> = entries.iter().map(|entry| entry.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "docs/readme.txt",
            "docs/sub/deep.bin",
            "docs/sub",
            "docs",
            "link",
            "../escape.txt"
        ],
        "the archive's own lines are no entry"
    );
    let readme = named(&entries, "docs/readme.txt");
    assert_eq!(readme.kind, ListedKind::File);
    assert_eq!((readme.size, readme.packed), (Some(12), Some(12)));
    assert_eq!(readme.mode, Some(0o644));
    assert!(!readme.readonly && !readme.encrypted);
    assert_eq!(
        readme.modified,
        Some(date(2024, 5, 17).at(14, 34, 56, 0)),
        "the time as printed, local"
    );
    let deep = named(&entries, "docs/sub/deep.bin");
    assert_eq!((deep.size, deep.packed), (Some(200_000), Some(1234)));
    assert!(deep.readonly, "no write bit");
    assert_eq!(
        deep.modified,
        Some(date(2024, 5, 17).at(14, 34, 56, 123_456_789))
    );
    assert_eq!(named(&entries, "docs").kind, ListedKind::Dir);
    assert_eq!(
        named(&entries, "link").kind,
        ListedKind::Symlink("docs/readme.txt".to_owned())
    );
}

#[test]
fn a_rar4_listing_from_windows_with_crlf_reads_the_dos_flags() {
    let entries = parse_listing(&fixture("rar4-windows.txt"));
    assert_eq!(entries.len(), 3);
    let report = named(&entries, "Report.doc");
    assert_eq!((report.size, report.packed), (Some(24_576), Some(6012)));
    assert_eq!(report.mode, None);
    assert!(!report.readonly && !report.hidden);
    let logo = named(&entries, "Images\\logo.png");
    assert!(logo.readonly && logo.hidden, "R and H");
    assert_eq!(named(&entries, "Images").kind, ListedKind::Dir);
    assert_eq!(
        report.modified,
        Some(date(2011, 3, 4).at(9, 15, 22, 0)),
        "no carriage return left in a value"
    );
}

#[test]
fn a_solid_archive_lists_every_entry_with_its_own_size() {
    let entries = parse_listing(&fixture("rar5-solid.txt"));
    let sizes: Vec<(&str, Option<u64>, Option<u64>)> = entries
        .iter()
        .map(|entry| (entry.name.as_str(), entry.size, entry.packed))
        .collect();
    assert_eq!(
        sizes,
        [
            ("a.txt", Some(6), Some(18)),
            ("b.txt", Some(6), Some(0)),
            ("c.txt", Some(6), Some(0))
        ]
    );
    assert!(
        entries.iter().all(|entry| !entry.encrypted),
        "solid is no encryption"
    );
}

#[test]
fn unicode_names_come_through_whole() {
    let entries = parse_listing(&fixture("rar5-unicode.txt"));
    let names: Vec<&str> = entries.iter().map(|entry| entry.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "Gr\u{fc}\u{df}e/na\u{ef}ve caf\u{e9}.txt",
            "\u{65e5}\u{672c}\u{8a9e}/\u{30c6}\u{30b9}\u{30c8}.txt",
            "\u{395}\u{3bb}\u{3bb}\u{3b7}\u{3bd}\u{3b9}\u{3ba}\u{3ac}: \u{3c3}\u{3b7}\u{3bc}\u{3b5}\u{3b9}\u{3ce}\u{3c3}\u{3b5}\u{3b9}\u{3c2}.txt",
        ],
        "a `: ` inside a name stays in the name"
    );
}

#[test]
fn encrypted_entries_are_marked_in_rar5_and_rar4() {
    let rar5 = parse_listing(&fixture("rar5-encrypted.txt"));
    assert!(!named(&rar5, "plain.txt").encrypted);
    assert!(
        named(&rar5, "secret.txt").encrypted,
        "CRC32 MAC and the flag"
    );
    let rar4 = parse_listing(&fixture("rar4-encrypted.txt"));
    assert!(named(&rar4, "secret.doc").encrypted);
}

/// With `-v` every volume lists its part of a split file; the scan keeps the first.
#[test]
fn a_volume_set_lists_a_split_file_once_per_volume() {
    let entries = parse_listing(&fixture("rar5-volumes.txt"));
    assert_eq!(entries.len(), 3);
    assert!(
        entries
            .iter()
            .all(|entry| entry.name == "big.bin" && entry.size == Some(300_000))
    );
}

/// Translated labels: the entry is found by its attribute string, the sizes by their place.
#[test]
fn a_listing_with_translated_labels_is_read_by_its_shape() {
    let entries = parse_listing(&fixture("rar5-localised.txt"));
    assert_eq!(entries.len(), 2);
    let file = named(&entries, "Bericht\\J\u{e4}nner.txt");
    assert_eq!(file.kind, ListedKind::File);
    assert_eq!((file.size, file.packed), (Some(120), Some(80)));
    assert_eq!(file.modified, Some(date(2024, 1, 2).at(3, 4, 5, 0)));
    assert_eq!(named(&entries, "Bericht").kind, ListedKind::Dir);
}

#[test]
fn an_unknown_size_and_odd_lines_are_no_number() {
    let entries = parse_listing(
        "        Name: stream.bin\n        Type: File\n        Size: ?\n Packed size: 77\n  Attributes: ..A....\n",
    );
    assert_eq!(entries.len(), 1);
    assert_eq!((entries[0].size, entries[0].packed), (None, Some(77)));
    for odd in [
        "",
        "\n\n\n",
        "no colon here",
        "Name: x",
        "  Attributes: -rw-r--r--\n",
        "        Name: \n  Attributes: -rw-r--r--\n",
        "        Name: x\n  Attributes: -rwzr--r--\n",
        "        Name: x\n  Attributes: ..A.Z..\n",
    ] {
        let listed = parse_listing(odd);
        assert!(listed.is_empty(), "{odd:?}: {listed:?}");
    }
}

/// A block of more lines than UnRAR ever prints is skipped, not kept growing.
#[test]
fn an_overlong_block_is_skipped() {
    let mut parser = Parser::default();
    assert!(parser.push("        Name: big").is_none());
    for index in 0..1000 {
        assert!(parser.push(&format!("     Line{index}: x")).is_none());
    }
    assert!(parser.push("  Attributes: -rw-r--r--").is_none());
    assert!(parser.push("").is_none(), "the overlong block is no entry");
    assert!(parser.push("        Name: next").is_none());
    assert!(parser.push("  Attributes: -rw-r--r--").is_none());
    let next = parser.finish().expect("the next block is read again");
    assert_eq!(next.name, "next");
}

#[test]
fn a_name_line_starts_an_entry_without_a_blank_line() {
    let entries = parse_listing(
        "        Name: a\n  Attributes: ..A....\n        Name: b\n  Attributes: ...D...\n",
    );
    let kinds: Vec<(&str, &ListedKind)> = entries
        .iter()
        .map(|entry| (entry.name.as_str(), &entry.kind))
        .collect();
    assert_eq!(kinds, [("a", &ListedKind::File), ("b", &ListedKind::Dir)]);
}

/// Recorded from RARLAB's UnRAR 7.12 for Linux (`lt -v -c- -cfg- -p- -y -scf`) on archives made
/// with RAR 7.12 (2026-12-06): the hand-written fixtures above follow the same layout.
#[test]
fn a_real_unrar_7_12_listing_reads_like_the_written_ones() {
    let entries = parse_listing(&fixture("rar5-real-unrar-7.12.txt"));
    let names: Vec<&str> = entries.iter().map(|entry| entry.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "a.txt",
            "sub/big.bin",
            "sub/b.txt",
            "\u{dc}n\u{ef} c\u{f8}d\u{e9}/\u{e7}.txt",
            "sub",
            "\u{dc}n\u{ef} c\u{f8}d\u{e9}"
        ]
    );
    let text = named(&entries, "a.txt");
    assert_eq!(text.kind, ListedKind::File);
    assert_eq!((text.size, text.packed), (Some(6), Some(6)));
    assert_eq!(text.mode, Some(0o644));
    assert!(!text.readonly && !text.encrypted);
    assert_eq!(
        text.modified,
        Some(date(2026, 12, 6).at(18, 18, 8, 620_368_825))
    );
    assert_eq!(
        named(&entries, "sub/big.bin").size,
        Some(200_000),
        "a size of six digits"
    );
    assert_eq!(named(&entries, "sub").kind, ListedKind::Dir);
}

#[test]
fn a_real_solid_listing_keeps_each_entrys_size() {
    let entries = parse_listing(&fixture("rar5-real-solid.txt"));
    assert_eq!(entries.len(), 6);
    assert_eq!(named(&entries, "sub/b.txt").size, Some(5));
    assert_eq!(named(&entries, "sub/big.bin").size, Some(200_000));
}

#[test]
fn a_real_encrypted_listing_marks_every_file_by_its_flags() {
    let entries = parse_listing(&fixture("rar5-real-encrypted.txt"));
    for name in ["a.txt", "sub/big.bin", "sub/b.txt"] {
        assert!(named(&entries, name).encrypted, "{name}: Flags: encrypted");
    }
    assert!(
        !named(&entries, "sub").encrypted,
        "a folder carries no flag"
    );
}

/// A real `-v` listing of two volumes names a split file in both, the folders once each.
#[test]
fn a_real_volume_listing_names_the_split_file_in_both_volumes() {
    let entries = parse_listing(&fixture("rar5-real-volumes.txt"));
    let split: Vec<&Listed> = entries
        .iter()
        .filter(|entry| entry.name == "sub/big.bin")
        .collect();
    assert_eq!(split.len(), 2, "{entries:#?}");
    assert!(split.iter().all(|entry| entry.size == Some(200_000)));
    assert_eq!(entries.len(), 7);
}
