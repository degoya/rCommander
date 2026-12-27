use iced::{
    Rectangle,
    event::Event,
    keyboard::{
        self, Key, Modifiers,
        key::{Named, NativeCode, Physical},
    },
};

use super::{Arrow, next, pressed};

fn place(x: f32, y: f32, width: f32) -> Rectangle {
    Rectangle {
        x,
        y,
        width,
        height: 28.0,
    }
}

/// The conflict question's shape: three answers, two under them, Rename to at the right end, and
/// Compare and Cancel in the last row.
fn rows() -> [Rectangle; 8] {
    [
        place(0.0, 0.0, 90.0),
        place(96.0, 0.0, 60.0),
        place(162.0, 0.0, 80.0),
        place(0.0, 38.0, 120.0),
        place(126.0, 38.0, 120.0),
        place(500.0, 76.0, 100.0),
        place(0.0, 114.0, 80.0),
        place(520.0, 114.0, 80.0),
    ]
}

#[test]
fn left_and_right_go_in_reading_order_round_the_end() {
    let rows = rows();
    assert_eq!(next(&rows, 0, Arrow::Right), Some(1));
    assert_eq!(next(&rows, 2, Arrow::Right), Some(3), "on to the next row");
    assert_eq!(next(&rows, 7, Arrow::Right), Some(0), "round the end");
    assert_eq!(next(&rows, 0, Arrow::Left), Some(7));
    assert_eq!(next(&rows, 3, Arrow::Left), Some(2));
}

#[test]
fn up_and_down_go_to_the_nearest_button_of_the_next_row() {
    let rows = rows();
    assert_eq!(next(&rows, 0, Arrow::Down), Some(3));
    assert_eq!(next(&rows, 2, Arrow::Down), Some(4), "the one under it");
    assert_eq!(next(&rows, 4, Arrow::Down), Some(5), "one row, not two");
    assert_eq!(next(&rows, 5, Arrow::Down), Some(7));
    assert_eq!(next(&rows, 7, Arrow::Up), Some(5));
    assert_eq!(next(&rows, 3, Arrow::Up), Some(0));
    assert_eq!(next(&rows, 1, Arrow::Up), None, "no row above");
    assert_eq!(next(&rows, 6, Arrow::Down), None, "no row below");
}

/// The dialog keeps the arrows a single row or a single button has no use for.
#[test]
fn a_single_row_has_no_up_and_down() {
    let row = &rows()[..3];
    assert_eq!(next(row, 1, Arrow::Up), None);
    assert_eq!(next(row, 1, Arrow::Down), None);
    for arrow in [Arrow::Left, Arrow::Right, Arrow::Up, Arrow::Down] {
        assert_eq!(next(&row[..1], 0, arrow), None, "{arrow:?}: one button");
        assert_eq!(next(&[], 0, arrow), None, "{arrow:?}: none");
    }
}

fn key(named: Named, modifiers: Modifiers, repeat: bool) -> Event {
    Event::Keyboard(keyboard::Event::KeyPressed {
        key: Key::Named(named),
        modified_key: Key::Named(named),
        physical_key: Physical::Unidentified(NativeCode::Unidentified),
        location: keyboard::Location::Standard,
        modifiers,
        text: None,
        repeat,
    })
}

/// A held arrow's repeats, meant for the file list, and an arrow with a modifier are none.
#[test]
fn only_a_fresh_arrow_alone_moves_the_ring() {
    let none = Modifiers::default();
    assert_eq!(
        pressed(&key(Named::ArrowDown, none, false)),
        Some(Arrow::Down)
    );
    assert_eq!(pressed(&key(Named::ArrowDown, none, true)), None, "held");
    for modifier in [Modifiers::CTRL, Modifiers::ALT, Modifiers::SHIFT] {
        assert_eq!(pressed(&key(Named::ArrowLeft, modifier, false)), None);
    }
    assert_eq!(pressed(&key(Named::Enter, none, false)), None);
}
