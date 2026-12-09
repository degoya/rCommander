use super::{Rect, clamp, wayland};

const fn rect(x: i32, y: i32, width: i32, height: i32) -> Rect {
    Rect {
        x,
        y,
        width,
        height,
    }
}

/// A primary monitor of 1920 x 1040 (taskbar below) and a second one at its right, 2560 x 1400.
const AREAS: [Rect; 2] = [rect(0, 0, 1920, 1040), rect(1920, 0, 2560, 1400)];

#[test]
fn a_window_on_a_monitor_stays_where_it_is() {
    let window = rect(200, 100, 900, 640);
    assert_eq!(clamp(window, &AREAS), window);
    let on_second = rect(2400, 300, 900, 640);
    assert_eq!(clamp(on_second, &AREAS), on_second);
}

#[test]
fn a_window_whose_title_bar_can_still_be_grabbed_stays() {
    // Mostly beyond the right edge, but 200 px of its title bar on the second monitor.
    let window = rect(4280, 500, 900, 640);
    assert_eq!(clamp(window, &AREAS), window);
}

#[test]
fn a_window_with_its_title_bar_above_every_monitor_comes_down() {
    let window = rect(300, -400, 900, 640);
    assert_eq!(clamp(window, &AREAS), rect(300, 0, 900, 640));
}

#[test]
fn a_window_on_a_monitor_that_is_gone_moves_to_the_primary() {
    // It was on a third monitor at the left that is no longer there.
    let window = rect(-1800, 200, 900, 640);
    assert_eq!(clamp(window, &AREAS), rect(0, 200, 900, 640));
}

#[test]
fn a_window_larger_than_the_monitor_it_lands_on_shrinks_to_it() {
    let window = rect(-3000, -2000, 2400, 1600);
    assert_eq!(clamp(window, &AREAS), rect(0, 0, 1920, 1040));
}

/// RC-120-22: a first size taller than a small screen's work area - the workspaces' 780 at 150 %
/// is about 1200 pixels - shrinks to it and stays on it.
#[test]
fn a_window_taller_than_its_monitor_shrinks_to_it_where_it_is() {
    let window = rect(300, 20, 1650, 1200);
    assert_eq!(clamp(window, &AREAS), rect(270, 0, 1650, 1040));
    let on_second = rect(2000, 100, 1650, 1500);
    assert_eq!(clamp(on_second, &AREAS), rect(2000, 0, 1650, 1400));
}

#[test]
fn a_window_moves_to_the_monitor_it_overlaps_most() {
    // Its title bar is above the screens; most of its body is on the second monitor.
    let window = rect(2000, -100, 900, 640);
    assert_eq!(clamp(window, &AREAS), rect(2000, 0, 900, 640));
}

#[test]
fn without_monitors_nothing_moves() {
    let window = rect(-5000, -5000, 900, 640);
    assert_eq!(clamp(window, &[]), window);
}

#[test]
fn wayland_is_read_as_winit_reads_it() {
    let env = |set: &'static [(&'static str, &'static str)]| {
        move |name: &str| {
            set.iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| std::ffi::OsString::from(value))
        }
    };
    assert!(wayland(env(&[("WAYLAND_DISPLAY", "wayland-1")])));
    assert!(wayland(env(&[("WAYLAND_SOCKET", "3")])));
    assert!(!wayland(env(&[("WAYLAND_DISPLAY", ""), ("DISPLAY", ":0")])));
    assert!(!wayland(env(&[("DISPLAY", ":0")])));
}
