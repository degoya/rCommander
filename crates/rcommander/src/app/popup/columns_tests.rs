use super::{Columns, GAP, PADDING, ROW_PADDING, measured};

/// Entries of the connection tree's, the queue's and the file list's menu that ran into each
/// other or past the card in a fixed width.
const ENTRIES: [(&str, &str); 4] = [
    ("Afficher dans la barre des lecteurs", "Space"),
    ("Verificar sumas de verificaci\u{f3}n", "Ctrl+Shift+F10"),
    ("Nach NAS & Sicherung der Bilder verschieben", ""),
    ("F2", "Ctrl+Shift+Alt+NumSubtract"),
];

/// The tests measure with whatever font the machine has; without one they would hold nothing.
#[test]
fn the_machine_has_a_font() {
    assert!(measured("Mark") > 10.0, "no font to measure with");
    assert!(measured("Mark all") > measured("Mark"));
    assert_eq!(measured(""), 0.0);
}

/// The widest label, the gap and the widest key, wherever they stand; no room for keys without
/// any.
#[test]
fn a_menu_is_as_wide_as_its_widest_label_and_its_widest_key() {
    let label = measured(ENTRIES[2].0);
    let key = measured(ENTRIES[3].1);
    let frame = 2.0 * (PADDING + ROW_PADDING);
    let width = Columns::of(ENTRIES).width();
    let least = label + GAP + key + frame;
    assert!((least..least + 3.0).contains(&width), "{width} for {least}");
    let without = Columns::of([(ENTRIES[2].0, "")]).width();
    let least = label + frame;
    assert!(
        (least..least + 2.0).contains(&without),
        "{without} for {least}"
    );
}
