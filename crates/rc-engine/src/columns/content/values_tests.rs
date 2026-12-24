use rc_vfs::EntryKind;

use super::*;

const ID: &str = "0193d3a0-1111-7abc-8def-0123456789ab";

fn field() -> PluginField {
    PluginField::new(ID, "width", None).expect("valid")
}

fn entry(name: &str) -> Entry {
    Entry::new(name, EntryKind::File)
}

/// The names in the order of `values`; `/` marks a folder.
fn sorted(values: &[(&str, Option<Value>)], descending: bool) -> Vec<String> {
    let mut order = ContentOrder::new(field());
    let mut entries = Vec::new();
    for (name, value) in values {
        let entry = match name.strip_suffix('/') {
            Some(folder) => Entry::new(folder, EntryKind::Dir),
            None => entry(name),
        };
        order.set(&entry, value.clone());
        entries.push(entry);
    }
    sort_by_content(entries, descending, Names::WINDOWS, &order)
        .into_iter()
        .map(|entry| entry.name)
        .collect()
}

#[test]
fn values_compare_by_their_kind() {
    let text = |text: &str| Some(Value::Text(text.to_owned()));
    let instant = |text: &str| Some(Value::Datetime(text.to_owned()));
    let cases = [
        [
            Some(Value::Integer(-2)),
            Some(Value::Integer(9)),
            Some(Value::Integer(10)),
        ],
        [
            Some(Value::Float(-0.5)),
            Some(Value::Float(0.25)),
            Some(Value::Float(1e9)),
        ],
        [
            Some(Value::Choice(0)),
            Some(Value::Choice(2)),
            Some(Value::Choice(11)),
        ],
        [
            Some(Value::Date("1999-12-31".to_owned())),
            Some(Value::Date("2025-01-02".to_owned())),
            Some(Value::Date("2025-11-19".to_owned())),
        ],
        // The offsets count: 01:00 at +02:00 is before 00:30 at Z.
        [
            instant("2025-11-19T01:00:00+02:00"),
            instant("2025-11-19T00:30:00Z"),
            instant("2025-11-19T00:00:00-03:00"),
        ],
        [text("file2"), text("File10"), text("zebra")],
    ];
    for [low, middle, high] in cases {
        let files = [("a", high), ("b", low), ("c", middle)];
        assert_eq!(sorted(&files, false), ["b", "c", "a"], "{files:?}");
        assert_eq!(sorted(&files, true), ["a", "c", "b"], "{files:?}");
    }
}

#[test]
fn folders_stay_first_and_files_without_a_value_last_both_ways() {
    let files = [
        ("y", None),
        ("b", Some(Value::Integer(1))),
        ("x", None),
        ("z/", None),
        ("a", Some(Value::Integer(2))),
        ("m/", None),
    ];
    assert_eq!(sorted(&files, false), ["m", "z", "b", "a", "x", "y"]);
    assert_eq!(sorted(&files, true), ["m", "z", "a", "b", "x", "y"]);
}

#[test]
fn a_changed_file_is_no_longer_known() {
    let mut order = ContentOrder::new(field());
    order.set(&entry("a"), None);
    assert!(order.knows(&entry("a")), "without a value it has answered");
    let grown = Entry {
        size: 5,
        ..entry("a")
    };
    assert!(!order.knows(&grown));
    assert!(!order.knows(&entry("b")));
}

/// Folders are in name order here in both directions, with `sort.folders_by_name` or without.
#[test]
fn folders_kept_by_name_change_nothing_by_a_plugins_value() {
    let entries = vec![
        entry("a"),
        Entry::new("z", EntryKind::Dir),
        entry("b"),
        Entry::new("m", EntryKind::Dir),
    ];
    let mut order = ContentOrder::new(field());
    order.set(&entries[0], Some(Value::Integer(2)));
    order.set(&entries[2], Some(Value::Integer(1)));
    let kept = Names {
        folders_by_name: true,
        ..Names::WINDOWS
    };
    for (descending, wanted) in [(false, ["m", "z", "b", "a"]), (true, ["m", "z", "a", "b"])] {
        for names in [Names::WINDOWS, kept] {
            let sorted = sort_by_content(entries.clone(), descending, names, &order);
            let sorted: Vec<&str> = sorted.iter().map(|entry| entry.name.as_str()).collect();
            assert_eq!(sorted, wanted, "{names:?}");
        }
    }
}
