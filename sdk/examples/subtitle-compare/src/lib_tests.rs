use super::types::{Change, ChangeKind, Comparison, Failure};
use super::{MAX_CHANGES, NOT_SRT, NOT_UTF8, UNREADABLE_NEW, UNREADABLE_OLD, compare};

const OLD: &str = "\
1
00:00:01,000 --> 00:00:03,000
The tide is late.

2
00:00:04,000 --> 00:00:06,000
So is the ferry,
as ever.

3
00:00:07,000 --> 00:00:09,000
Fog!

4
00:00:10,000 --> 00:00:12,000
Ring the bell.
";

fn found(new: &str) -> Comparison {
    compare(OLD.as_bytes(), new.as_bytes()).expect("two subtitle files")
}

fn only(comparison: &Comparison) -> &Change {
    assert_eq!(comparison.changes.len(), 1, "{:#?}", comparison.changes);
    &comparison.changes[0]
}

#[test]
fn the_same_subtitles_are_no_change_whatever_their_numbers() {
    let new = OLD.replace("1\n00", "7\n00").replace('\n', "\r\n");
    assert_eq!(found(&new), Comparison::default());
    assert_eq!(compare(b"", b""), Ok(Comparison::default()));
}

#[test]
fn an_added_cue_is_the_only_change_though_all_after_it_are_renumbered() {
    let new = OLD.replace("4\n00:00:10", "5\n00:00:10").replace(
        "Fog!\n",
        "Fog!\n\n4\n00:00:09,200 --> 00:00:09,800\nWhere?\n",
    );
    let found = found(&new);
    let added = only(&found);
    assert_eq!(added.kind, ChangeKind::Added);
    assert_eq!(added.path, "00:00:09,200");
    assert_eq!((added.old_line, added.new_line), (None, Some(15)));
    assert_eq!(added.old_value, None);
    assert_eq!(added.new_value.as_deref(), Some("Where?"));
    assert_eq!(found.summary.added, 1);
}

#[test]
fn a_removed_cue_shows_what_it_said() {
    let new = OLD.replace("3\n00:00:07,000 --> 00:00:09,000\nFog!\n\n", "");
    let found = found(&new);
    let removed = only(&found);
    assert_eq!(removed.kind, ChangeKind::Removed);
    assert_eq!((removed.old_line, removed.new_line), (Some(11), None));
    assert_eq!(removed.old_value.as_deref(), Some("Fog!"));
    assert_eq!(found.summary.removed, 1);
}

#[test]
fn another_text_at_the_same_time_is_a_change_of_the_text() {
    let found = found(&OLD.replace("as ever.", "as always."));
    let changed = only(&found);
    assert_eq!(changed.kind, ChangeKind::Changed);
    assert_eq!(changed.path, "00:00:04,000");
    assert_eq!(changed.column.as_deref(), Some("text"));
    let old = changed.old_value.as_deref();
    assert_eq!(old, Some("So is the ferry, / as ever."));
    let new = changed.new_value.as_deref();
    assert_eq!(new, Some("So is the ferry, / as always."));
    assert_eq!((changed.old_line, changed.new_line), (Some(7), Some(7)));
}

#[test]
fn a_text_that_stays_longer_is_a_change_of_its_end() {
    let found = found(&OLD.replace("--> 00:00:09,000", "--> 00:00:09,500"));
    let changed = only(&found);
    assert_eq!(changed.kind, ChangeKind::Changed);
    assert_eq!(changed.column.as_deref(), Some("end"));
    assert_eq!(changed.old_value.as_deref(), Some("00:00:09,000"));
    assert_eq!(changed.new_value.as_deref(), Some("00:00:09,500"));
    assert_eq!(changed.new_line, Some(11));
}

/// Every cue starts where the one after it did: moved, all of them, and none rewritten.
#[test]
fn a_shifted_file_has_moved_cues_only() {
    let new = OLD
        .replace(
            "00:00:10,000 --> 00:00:12,000",
            "00:00:13,000 --> 00:00:15,000",
        )
        .replace(
            "00:00:07,000 --> 00:00:09,000",
            "00:00:10,000 --> 00:00:12,000",
        )
        .replace(
            "00:00:04,000 --> 00:00:06,000",
            "00:00:07,000 --> 00:00:09,000",
        )
        .replace(
            "00:00:01,000 --> 00:00:03,000",
            "00:00:04,000 --> 00:00:06,000",
        );
    let found = found(&new);
    assert_eq!(found.summary.moved, 4);
    assert_eq!(found.changes.len(), 4);
    let first = &found.changes[0];
    assert_eq!(first.path, "00:00:01,000");
    assert_eq!(first.column.as_deref(), Some("time"));
    let old = first.old_value.as_deref();
    assert_eq!(old, Some("00:00:01,000 --> 00:00:03,000"));
    let new = first.new_value.as_deref();
    assert_eq!(new, Some("00:00:04,000 --> 00:00:06,000"));
    assert_eq!((first.old_line, first.new_line), (Some(2), Some(2)));
}

/// The same word twice: the cue that stayed is paired with itself, not with its double.
#[test]
fn a_repeated_text_is_paired_by_its_time_first() {
    let old = "00:00:01,000 --> 00:00:02,000\nYes.\n\n00:00:05,000 --> 00:00:06,000\nYes.\n";
    let new = "00:00:05,000 --> 00:00:06,000\nYes.\n";
    let found = compare(old.as_bytes(), new.as_bytes()).expect("two subtitle files");
    let removed = only(&found);
    assert_eq!(removed.kind, ChangeKind::Removed);
    assert_eq!(removed.path, "00:00:01,000");
}

#[test]
fn changes_come_in_the_order_of_their_times() {
    let new = OLD
        .replace("The tide is late.", "The tide is early.")
        .replace(
            "Ring the bell.\n",
            "Ring the bell.\n\n00:00:05,000 --> 00:00:05,500\nHush.\n",
        )
        .replace("Fog!", "Mist!");
    let found = found(&new);
    let paths: Vec<&str> = found.changes.iter().map(|c| c.path.as_str()).collect();
    assert_eq!(paths, ["00:00:01,000", "00:00:05,000", "00:00:07,000"]);
}

#[test]
fn a_block_without_a_time_is_a_notice_of_its_file() {
    let broken = format!("{OLD}\nlost line\n\nand another\n");
    let new = compare(OLD.as_bytes(), broken.as_bytes()).expect("still subtitles");
    assert!(new.changes.is_empty());
    assert_eq!(new.notices.len(), 1);
    assert_eq!(new.notices[0].code, UNREADABLE_NEW);
    let params: Vec<(&str, &str)> = new.notices[0]
        .params
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    assert_eq!(params, [("count", "2"), ("line", "18")]);
    let old = compare(broken.as_bytes(), OLD.as_bytes()).expect("still subtitles");
    assert_eq!(old.notices[0].code, UNREADABLE_OLD);
}

/// A list never looks whole when it is not: cut at the limit, counted to the end.
#[test]
fn a_long_list_is_cut_and_says_so() {
    let many = |count: usize| {
        (0..count)
            .map(|at| {
                let time = super::shown(at as u64 * 1000);
                format!("{time} --> {time}\nLine {at}\n\n")
            })
            .collect::<String>()
    };
    let whole = compare(b"", many(MAX_CHANGES).as_bytes()).expect("subtitles");
    assert_eq!(whole.changes.len(), MAX_CHANGES);
    assert!(!whole.summary.truncated);
    let cut = compare(b"", many(MAX_CHANGES + 5).as_bytes()).expect("subtitles");
    assert_eq!(cut.changes.len(), MAX_CHANGES);
    assert!(cut.summary.truncated);
    assert_eq!(cut.summary.added as usize, MAX_CHANGES + 5);
    assert_eq!(cut.changes[0].path, "00:00:00,000");
}

#[test]
fn what_is_no_subtitle_file_is_refused() {
    let latin = b"1\n00:00:01,000 --> 00:00:02,000\nCaf\xe9\n";
    for (bytes, code) in [
        (latin.as_slice(), NOT_UTF8),
        (b"\xff\xfe1\x00".as_slice(), NOT_UTF8),
        (
            b"[Script Info]\nTitle: another format\n".as_slice(),
            NOT_SRT,
        ),
    ] {
        let refused = Err(Failure::bad(code));
        assert_eq!(compare(bytes, OLD.as_bytes()), refused);
        assert_eq!(compare(OLD.as_bytes(), bytes), refused);
    }
}

#[test]
fn every_code_has_its_text() {
    let english = include_str!("../locales/en.json");
    for code in [NOT_UTF8, NOT_SRT, UNREADABLE_OLD, UNREADABLE_NEW] {
        assert!(english.contains(&format!("\"{code}\"")), "{code}");
    }
}
