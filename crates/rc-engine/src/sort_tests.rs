use std::{
    cmp::Ordering,
    time::{Duration, SystemTime},
};

use rc_vfs::{Entry, EntryKind};

use super::*;

fn entry(name: &str, dir: bool, size: u64, age: u64) -> Entry {
    Entry {
        size,
        modified: Some(SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000 - age)),
        ..Entry::new(
            name.to_owned(),
            if dir { EntryKind::Dir } else { EntryKind::File },
        )
    }
}

/// `src/` and `docs/` (directories), then four files: name, size, age in seconds.
fn listing() -> Vec<Entry> {
    vec![
        entry("file10.txt", false, 300, 30),
        entry("src", true, 0, 5),
        entry("File2.md", false, 100, 10),
        entry("b.rs", false, 200, 40),
        entry("docs", true, 0, 50),
        entry("a", false, 400, 20),
    ]
}

fn sorted(order: SortOrder) -> Vec<String> {
    let mut entries = listing();
    sort_entries(&mut entries, order, Names::WINDOWS);
    entries.into_iter().map(|entry| entry.name).collect()
}

fn order(key: SortKey, descending: bool) -> SortOrder {
    SortOrder { key, descending }
}

#[test]
fn names_compare_naturally_and_without_case() {
    assert_eq!(natural_cmp("file2", "file10"), Ordering::Less);
    assert_eq!(natural_cmp("File2", "file10"), Ordering::Less);
    assert_eq!(natural_cmp("a", "B"), Ordering::Less);
    assert_eq!(natural_cmp("x9y", "x09y"), Ordering::Equal);
    assert_eq!(natural_cmp("abc", "ab"), Ordering::Greater);
    assert_eq!(natural_cmp("", ""), Ordering::Equal);
    assert_eq!(natural_cmp("img99", "img100a"), Ordering::Less);
    assert_eq!(
        natural_cmp("v12345678901234567890", "v9"),
        Ordering::Greater,
        "digit runs longer than any integer"
    );
}

/// Total Commander shows Windows' order: `_` and other symbols before digits, digits before
/// letters (owner's Windows test 2026-10-18).
#[test]
fn symbols_come_before_digits_and_digits_before_letters() {
    let mut names = [
        "zeta",
        "2024",
        "_drafts",
        "$RECYCLE.BIN",
        "[old]",
        "10",
        "Alpha",
        "_a",
    ];
    names.sort_by(|a, b| natural_cmp(a, b));
    assert_eq!(
        names,
        [
            "$RECYCLE.BIN",
            "[old]",
            "_a",
            "_drafts",
            "10",
            "2024",
            "Alpha",
            "zeta"
        ]
    );
    assert_eq!(natural_cmp("_x", "1x"), Ordering::Less);
    assert_eq!(natural_cmp("9", "a"), Ordering::Less);
    assert_eq!(natural_cmp("a_b", "a1b"), Ordering::Less);
}

/// The owner's drive in Total Commander (2026-10-19): the hyphens of `--- incoming ---` are
/// passed over, so it sorts by its leading blank, before every other symbol; names otherwise
/// equal are told apart by their hyphens.
#[test]
fn hyphens_and_apostrophes_count_only_between_otherwise_equal_names() {
    let mut names = [
        "test",
        "System Volume Information",
        "rdownloader-windows-x86_64",
        "rdownloader-capture-windows-x86_64",
        "mp3",
        "_fix",
        "_AI_Tracks",
        "_2stick",
        "$RECYCLE.BIN",
        "--- incoming ---",
    ];
    names.sort_by(|a, b| natural_cmp(a, b));
    assert_eq!(
        names,
        [
            "--- incoming ---",
            "$RECYCLE.BIN",
            "_2stick",
            "_AI_Tracks",
            "_fix",
            "mp3",
            "rdownloader-capture-windows-x86_64",
            "rdownloader-windows-x86_64",
            "System Volume Information",
            "test",
        ]
    );
    assert_eq!(natural_cmp("don't", "dont"), Ordering::Greater);
    assert_eq!(natural_cmp("re-do", "redo"), Ordering::Greater);
    assert_ne!(natural_cmp("re-do", "redo"), Ordering::Equal);
}

#[test]
fn every_key_sorts_both_ways_with_directories_on_top() {
    assert_eq!(
        sorted(order(SortKey::Name, false)),
        ["docs", "src", "a", "b.rs", "File2.md", "file10.txt"]
    );
    assert_eq!(
        sorted(order(SortKey::Name, true)),
        ["src", "docs", "file10.txt", "File2.md", "b.rs", "a"]
    );
    assert_eq!(
        sorted(order(SortKey::Ext, false)),
        ["docs", "src", "a", "File2.md", "b.rs", "file10.txt"]
    );
    assert_eq!(
        sorted(order(SortKey::Ext, true)),
        ["docs", "src", "file10.txt", "b.rs", "File2.md", "a"]
    );
    assert_eq!(
        sorted(order(SortKey::Size, false)),
        ["docs", "src", "File2.md", "b.rs", "file10.txt", "a"]
    );
    assert_eq!(
        sorted(order(SortKey::Size, true)),
        ["docs", "src", "a", "file10.txt", "b.rs", "File2.md"]
    );
    // Newest first is descending: src is younger than docs.
    assert_eq!(
        sorted(order(SortKey::Date, true)),
        ["src", "docs", "File2.md", "a", "file10.txt", "b.rs"]
    );
    assert_eq!(
        sorted(order(SortKey::Date, false)),
        ["docs", "src", "b.rs", "file10.txt", "a", "File2.md"]
    );
}

#[test]
fn choosing_a_key_again_turns_the_direction_around() {
    let by_name = SortOrder::default();
    assert_eq!(by_name, order(SortKey::Name, false));
    assert_eq!(by_name.choose(SortKey::Name), order(SortKey::Name, true));
    assert_eq!(by_name.choose(SortKey::Size), order(SortKey::Size, true));
    assert_eq!(by_name.choose(SortKey::Date), order(SortKey::Date, true));
    assert_eq!(
        by_name.choose(SortKey::Date).choose(SortKey::Date),
        order(SortKey::Date, false)
    );
    assert_eq!(by_name.choose(SortKey::Ext), order(SortKey::Ext, false));
}

#[test]
fn the_extension_is_a_files_last_dot_but_not_a_leading_one() {
    assert_eq!(extension(&entry("a.tar.gz", false, 0, 0)), "gz");
    assert_eq!(extension(&entry(".bashrc", false, 0, 0)), "");
    assert_eq!(extension(&entry("noext", false, 0, 0)), "");
    assert_eq!(extension(&entry("dir.d", true, 0, 0)), "");
    // A flat view names a file with its folders: only the last part has the extension.
    let nested = format!("sub.d{}file", std::path::MAIN_SEPARATOR);
    assert_eq!(extension(&entry(&nested, false, 0, 0)), "");
    let hidden = format!("sub{}.bashrc", std::path::MAIN_SEPARATOR);
    assert_eq!(extension(&entry(&hidden, false, 0, 0)), "");
    let both = format!("a.b{}c.txt", std::path::MAIN_SEPARATOR);
    assert_eq!(extension(&entry(&both, false, 0, 0)), "txt");
}

/// `sort.names` linux: the byte order of `ls` in the C locale - capitals before small letters,
/// symbols by their code, hyphens as any other character; digits by value only with
/// `sort.numbers_by_value` (owner, 2026-10-19).
#[test]
fn linux_order_is_byte_order_with_numbers_by_value_on_request() {
    let mut names = ["b", "_x", "B", "--- in", "a10", "a2", "$R"];
    let linux = Names {
        linux: true,
        ..Names::WINDOWS
    };
    names.sort_by(|a, b| compare_names(a, b, linux));
    assert_eq!(names, ["$R", "--- in", "B", "_x", "a2", "a10", "b"]);
    let strict = Names {
        linux: true,
        numbers: false,
        ..Names::WINDOWS
    };
    names.sort_by(|a, b| compare_names(a, b, strict));
    assert_eq!(names, ["$R", "--- in", "B", "_x", "a10", "a2", "b"]);
    let windows_strict = Names {
        numbers: false,
        ..Names::WINDOWS
    };
    assert_eq!(compare_names("a10", "a2", windows_strict), Ordering::Less);
    assert_eq!(
        compare_names("a10", "a2", Names::WINDOWS),
        Ordering::Greater
    );
}

/// `by_target`: Linux' order on a server, inside WSL and in an archive lying there; Windows' on
/// this Windows machine's drives (Linux' when it is none).
#[test]
fn by_target_takes_the_order_of_the_system_the_panel_shows() {
    set_names(NameOrder::ByTarget, true);
    let server = VfsPath {
        backend: BackendId::sftp(1),
        path: "/home".into(),
    };
    assert!(names_for(&server).linux);
    let wsl = VfsPath::local(r"\\wsl.localhost\Debian\home");
    let local = VfsPath::local(r"C:\Users");
    if cfg!(windows) {
        assert!(names_for(&wsl).linux);
        assert!(!names_for(&local).linux);
    } else {
        assert!(names_for(&local).linux);
    }
    set_names(NameOrder::Windows, false);
    assert_eq!(
        names_for(&server),
        Names {
            numbers: false,
            ..Names::WINDOWS
        }
    );
    set_names(NameOrder::Windows, true);
}

/// RC-080-70: entries sorted into a sorted listing land where a sort of the whole would put
/// them, for every key and direction.
#[test]
fn merging_new_entries_is_sorting_the_whole() {
    for key in [SortKey::Name, SortKey::Ext, SortKey::Size, SortKey::Date] {
        for descending in [false, true] {
            let order = order(key, descending);
            for split in 0..=listing().len() {
                let mut first = listing();
                let fresh = first.split_off(split);
                sort_entries(&mut first, order, Names::WINDOWS);
                let merged: Vec<String> = merge_sorted(first, fresh, order, Names::WINDOWS)
                    .into_iter()
                    .map(|entry| entry.name)
                    .collect();
                assert_eq!(merged, sorted(order), "{order:?} split at {split}");
            }
        }
    }
}

fn timed(name: &str, created: u64, accessed: u64) -> Entry {
    Entry {
        created: Some(SystemTime::UNIX_EPOCH + Duration::from_secs(created)),
        accessed: Some(SystemTime::UNIX_EPOCH + Duration::from_secs(accessed)),
        ..entry(name, false, 0, 0)
    }
}

/// A column set's keys (RC-100-90): creation and last access start newest first, the comment
/// from A.
#[test]
fn created_and_accessed_sort_by_their_times_newest_first() {
    assert!(SortKey::Created.descending_first());
    assert!(SortKey::Accessed.descending_first());
    assert!(!SortKey::Comment.descending_first());
    let names = |key| {
        let mut entries = vec![timed("a", 1, 30), timed("b", 3, 10), timed("c", 2, 20)];
        sort_entries(
            &mut entries,
            SortOrder::default().choose(key),
            Names::WINDOWS,
        );
        entries
            .into_iter()
            .map(|entry| entry.name)
            .collect::<Vec<_>>()
    };
    assert_eq!(names(SortKey::Created), ["b", "c", "a"]);
    assert_eq!(names(SortKey::Accessed), ["a", "c", "b"]);
}

#[test]
fn comments_sort_after_the_folders_and_an_entry_without_one_comes_first() {
    let comments: crate::columns::FolderComments = [
        ("file10.txt".to_owned(), "zebra".to_owned()),
        ("FILE2.MD".to_owned(), "apple".to_owned()),
        ("src".to_owned(), "b-folder".to_owned()),
        ("docs".to_owned(), "a-folder".to_owned()),
    ]
    .into_iter()
    .collect();
    let names = |descending| {
        sort_by_comments(listing(), descending, Names::WINDOWS, &comments)
            .into_iter()
            .map(|entry| entry.name)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        names(false),
        ["docs", "src", "a", "b.rs", "File2.md", "file10.txt"],
        "case does not count for the name looked up; no comment sorts first, then by name"
    );
    assert_eq!(
        names(true),
        ["src", "docs", "file10.txt", "File2.md", "b.rs", "a"]
    );
    let mut by_key = listing();
    sort_entries(
        &mut by_key,
        SortOrder::default().choose(SortKey::Comment),
        Names::WINDOWS,
    );
    assert_eq!(
        by_key.first().map(|entry| entry.name.as_str()),
        Some("docs"),
        "without the comments the key sorts by name"
    );
}

/// RC-110-84: a letter with an accent sorts at its base letter, as in Explorer and Total
/// Commander - `\u{C4}pfel`, `\u{C9}clair` and `\u{D6}lbild` among the A, E and O, not after
/// `Zebra`; between names equal without accents the one without them comes first.
#[test]
fn accented_letters_sort_at_their_base_letter() {
    let mut names = [
        "Zebra",
        "\u{D6}lbild",
        "Apfelbaum",
        "A\u{308}pfel",
        "Orange",
        "\u{C9}clair",
        "Apfel",
        "Eclair",
    ];
    names.sort_by(|a, b| natural_cmp(a, b));
    assert_eq!(
        names,
        [
            "Apfel",
            "A\u{308}pfel",
            "Apfelbaum",
            "Eclair",
            "\u{C9}clair",
            "\u{D6}lbild",
            "Orange",
            "Zebra",
        ],
        "a decomposed umlaut sorts as the composed one"
    );
    assert_eq!(natural_cmp("\u{C4}pfel", "Apfel"), Ordering::Greater);
    assert_eq!(natural_cmp("\u{C4}pfel", "Apfelbaum"), Ordering::Less);
    assert_eq!(
        natural_cmp("\u{E4}", "b"),
        Ordering::Less,
        "small letters too"
    );
    assert_eq!(
        natural_cmp("\u{C4}10", "A9"),
        Ordering::Greater,
        "numbers still by value"
    );
    assert_eq!(
        natural_cmp("\u{AC01}", "\u{AC00}\u{B098}"),
        Ordering::Greater,
        "a Hangul syllable is no letter with accents: it keeps its order"
    );
    let linux = Names {
        linux: true,
        ..Names::WINDOWS
    };
    assert_eq!(
        compare_names("\u{C4}pfel", "Zebra", linux),
        Ordering::Greater,
        "the Linux order stays the byte order"
    );
}

/// RC-110-84: the sharp s sorts as `ss`, after `ss` itself.
#[test]
fn sharp_s_sorts_as_double_s() {
    let mut names = ["Strast", "Stra\u{DF}e", "Strasse", "Straf"];
    names.sort_by(|a, b| natural_cmp(a, b));
    assert_eq!(names, ["Straf", "Strasse", "Stra\u{DF}e", "Strast"]);
    assert_eq!(natural_cmp("Stra\u{DF}e", "Strasz"), Ordering::Less);
    assert_eq!(
        natural_cmp("STRA\u{1E9E}E", "stra\u{DF}e"),
        Ordering::Equal,
        "the capital sharp s is the small one but for case"
    );
}

/// RC-110-84: names equal but for their accents and case sort the same whatever order they
/// arrive in - the order stays total.
#[test]
fn names_with_and_without_accents_sort_stably() {
    let names = [
        "\u{C9}clair",
        "Eclair",
        "\u{E9}clair",
        "eclair",
        "E\u{301}clair",
    ];
    let expected = [
        "Eclair",
        "eclair",
        "E\u{301}clair",
        "\u{C9}clair",
        "\u{E9}clair",
    ];
    for turn in 0..names.len() {
        for reversed in [false, true] {
            let mut arrived: Vec<&str> = names.iter().copied().cycle().skip(turn).take(5).collect();
            if reversed {
                arrived.reverse();
            }
            let mut entries: Vec<Entry> = arrived
                .into_iter()
                .map(|name| entry(name, false, 0, 0))
                .collect();
            sort_entries(&mut entries, SortOrder::default(), Names::WINDOWS);
            let sorted: Vec<&str> = entries.iter().map(|entry| entry.name.as_str()).collect();
            assert_eq!(sorted, expected, "turn {turn}, reversed {reversed}");
        }
    }
}

/// RC-120-16: counted folders by their size, one not counted below every counted one, the files
/// untouched; an order that holds already is no copy.
#[test]
fn counted_folders_sort_by_their_size() {
    let listing = vec![
        entry("a", true, 0, 0),
        entry("b", true, 0, 0),
        entry("c", true, 0, 0),
        entry("d", true, 0, 0),
        entry("x.txt", false, 9, 0),
        entry("y.txt", false, 1, 0),
    ];
    let counted = |name: &str| match name {
        "a" => Some(5),
        "b" => Some(50),
        "d" => Some(5),
        _ => None,
    };
    let names = |entries: &[Entry]| entries.iter().map(|e| e.name.clone()).collect::<Vec<_>>();
    let largest = dirs_by_size(&listing, true, counted).expect("moved");
    assert_eq!(names(&largest), ["b", "a", "d", "c", "x.txt", "y.txt"]);
    let smallest = dirs_by_size(&listing, false, counted).expect("moved");
    assert_eq!(names(&smallest), ["c", "a", "d", "b", "x.txt", "y.txt"]);
    assert!(dirs_by_size(&largest, true, counted).is_none());
    assert!(dirs_by_size(&listing, true, |_| None).is_none());
}

#[test]
fn an_order_is_written_by_and_read_as_key_too() {
    let order = SortOrder {
        key: SortKey::Size,
        descending: true,
    };
    let written = serde_json::to_string(&order).expect("written");
    assert_eq!(written, r#"{"by":"size","descending":true}"#);
    for stored in [written.as_str(), r#"{"key":"size","descending":true}"#] {
        assert_eq!(
            serde_json::from_str::<SortOrder>(stored).expect("read"),
            order
        );
    }
}
