use super::*;
use crate::{Keymap, Overrides, PanelView};

fn chord(text: &str) -> Chord {
    text.parse().expect("a chord")
}

/// The virus check has no key as delivered and no row of the keymap; a key the person gives it is
/// kept like any other deviation, runs the check and goes again with a reset.
#[test]
fn the_virus_check_takes_a_key_the_person_gives_it() {
    let mut keymap = Keymap::standard();
    assert!(keymap.rows().iter().all(|row| row.name != SCAN_ROW));
    keymap
        .assign(chord("Ctrl+Alt+Shift+Y"), SCAN_ROW)
        .expect("a free key");
    assert_eq!(
        keymap.lookup(&chord("Ctrl+Alt+Shift+Y"), PanelView::Files),
        keyless_command(SCAN_ROW).as_ref()
    );
    let text = keymap.overrides().to_string();
    let overrides = Overrides::parse(&text).expect("reads");
    let (again, stale) = Keymap::with_overrides(&overrides);
    assert!(stale.is_empty(), "{stale:?}");
    assert_eq!(again.key_of(SCAN_ROW), Some(&chord("Ctrl+Alt+Shift+Y")));
    keymap.reset(SCAN_ROW);
    assert_eq!(keymap.key_of(SCAN_ROW), None);
    assert!(keymap.overrides().is_empty());
}

#[test]
fn only_the_named_rows_are_without_a_key() {
    let row = keyless_row(SCAN_ROW).expect("the virus check");
    assert_eq!((row.keys.as_str(), row.changed), ("", false));
    assert_eq!(keyless_row("copy"), None);
    assert_eq!(keyless_command("scan.save_report"), None);
}
