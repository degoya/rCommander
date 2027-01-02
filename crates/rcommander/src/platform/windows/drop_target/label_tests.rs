//! Where the sign lies, and that its window is there while it is shown.

use windows_sys::Win32::UI::WindowsAndMessaging::{GetWindowRect, IsWindow, IsWindowVisible};

use super::*;

const WORK: RECT = RECT {
    left: 0,
    top: 0,
    right: 1000,
    bottom: 800,
};
const SIGN: SIZE = SIZE { cx: 200, cy: 30 };

fn lies(x: i32, y: i32) -> (i32, i32) {
    let at = beside(POINT { x, y }, SIGN, (16, 44), WORK);
    (at.x, at.y)
}

#[test]
fn the_sign_lies_below_the_pointer_and_never_leaves_the_screen() {
    assert_eq!(lies(100, 100), (116, 144));
    assert_eq!(lies(900, 100), (684, 144), "on the other side");
    assert_eq!(lies(100, 790), (116, 716), "above it");
    assert_eq!(lies(-50, -90), (0, 0), "held inside");
}

#[test]
fn a_color_is_told_from_blue_to_red() {
    assert_eq!(rgb(Color::from_rgb8(0x12, 0x34, 0x56)), 0x0056_3412);
}

#[test]
fn the_sign_is_seen_grows_with_its_words_and_goes() {
    let look = Look {
        back: Color::WHITE,
        text: Color::BLACK,
        edge: Color::BLACK,
    };
    let mut label = Label::new().expect("a window");
    let window = label.window();
    let at = POINT { x: 10, y: 10 };
    let mut wide = |text: &str| {
        label.show(text, &look, at, null_mut());
        let mut area = RECT::default();
        // SAFETY: a window of this thread, and a rectangle of ours.
        let there = unsafe { IsWindowVisible(window) != 0 };
        // SAFETY: as above.
        unsafe { GetWindowRect(window, &raw mut area) };
        assert!(there, "shown");
        area.right - area.left
    };
    let short = wide("Copy to D:\\");
    assert!(short > 2 * PAD.0);
    assert!(wide("Copy to D:\\Pictures\\Summer") > short);
    label.hide();
    // SAFETY: no pointers.
    assert_eq!(unsafe { IsWindowVisible(window) }, 0);
    drop(label);
    // SAFETY: no pointers; a window that is gone is an answer.
    assert_eq!(unsafe { IsWindow(window) }, 0);
}
