use iced::Color;

use super::{MIN_BORDER_CONTRAST, Status, backgrounds, fit, readable};
use crate::theme::{
    colours::{MIN_CONTRAST, contrast, over},
    dark, hex, light,
    system::DEFAULT_ACCENT,
};

/// Fluent keeps WinUI's colours as they are: they read on its backgrounds without a step.
#[test]
fn fluent_keeps_winuis_status_colours() {
    assert_eq!(light::tokens(DEFAULT_ACCENT.light).status, Status::LIGHT);
    assert_eq!(dark::tokens(DEFAULT_ACCENT.dark).status, Status::DARK);
}

/// The dark look's status colours are its own: the light ones fell to 2.6:1 on its surface.
#[test]
fn the_dark_look_reads_its_status_colours() {
    let look = dark::tokens(DEFAULT_ACCENT.dark);
    for colour in [look.status.danger, look.status.warning, look.status.success] {
        for back in backgrounds(&look) {
            assert!(
                contrast(colour, back) >= MIN_CONTRAST,
                "{colour:?} on {back:?}"
            );
        }
    }
    assert!(contrast(Status::LIGHT.danger, look.surface) < MIN_CONTRAST);
}

/// A colour that falls short is darkened (light) or lightened (dark) just enough; where nothing
/// short of black or white reads, black or white it is.
#[test]
fn a_colour_moves_until_it_reads() {
    let tinted = hex(0xDCD5AC, 1.0);
    let moved = readable(Status::LIGHT.warning, false, &[tinted], MIN_CONTRAST);
    assert!(contrast(moved, tinted) >= MIN_CONTRAST);
    assert!(contrast(Status::LIGHT.warning, tinted) < MIN_CONTRAST);
    assert!(moved.r < Status::LIGHT.warning.r);
    let grey = hex(0x808080, 1.0);
    assert_eq!(
        readable(Status::DARK.danger, true, &[grey], 21.0),
        Color::WHITE
    );
    assert_eq!(
        readable(Status::LIGHT.danger, false, &[grey], 21.0),
        Color::BLACK
    );
}

/// A person's own theme with a surface of its own gets status colours and a field border that
/// read on it: a theme file names none of them.
#[test]
fn an_own_surface_gets_fitted_colours() {
    for (dark, surface) in [(false, 0xE6E7ED), (true, 0x4A4A4A)] {
        let mut look = if dark {
            dark::tokens(DEFAULT_ACCENT.dark)
        } else {
            light::tokens(DEFAULT_ACCENT.light)
        };
        look.surface = hex(surface, 1.0);
        look.list_fill = look.surface;
        fit(&mut look);
        let status = look.status;
        for back in backgrounds(&look) {
            for colour in [status.danger, status.warning, status.success] {
                assert!(
                    contrast(colour, back) >= MIN_CONTRAST,
                    "{colour:?} on {back:?}"
                );
            }
            assert!(contrast(status.field, back) >= MIN_BORDER_CONTRAST);
        }
    }
}

/// A person's accent in a light and a dark look: the accent stays as chosen, as text it reads on
/// the window, the surface, the header, the lists and every fill of a row, the active cursor's
/// included; the marks of a look without marks of its own are the same colour (RC-130-45).
#[test]
fn every_accent_reads_as_text_in_both_looks() {
    let shades = [0_u8, 51, 102, 153, 204, 255];
    for red in shades {
        for green in shades {
            for blue in shades {
                let accent = Color::from_rgb8(red, green, blue);
                for look in [light::tokens(accent), dark::tokens(accent)] {
                    assert_eq!(look.accent, accent);
                    assert_eq!(look.marked, look.accent_text);
                    let rows = [
                        look.stripe_fill,
                        look.selected_fill,
                        look.cursor_fill_inactive,
                        look.cursor_fill,
                    ]
                    .map(|fill| over(fill, look.list_fill));
                    for back in backgrounds(&look).into_iter().chain(rows) {
                        let ratio = contrast(look.accent_text, back);
                        assert!(
                            ratio >= MIN_CONTRAST,
                            "{accent:?}, dark {}: {ratio:.2}:1 on {back:?}",
                            look.dark
                        );
                    }
                }
            }
        }
    }
}

/// An accent that reads is drawn as it is: Windows' default blue in both of Fluent's looks.
#[test]
fn a_readable_accent_is_not_moved() {
    for look in [
        light::tokens(DEFAULT_ACCENT.light),
        dark::tokens(DEFAULT_ACCENT.dark),
    ] {
        assert_eq!(look.accent_text, look.accent);
        assert_eq!(look.marked, look.accent);
    }
}

/// Where no shade of the accent reads - a light look with one dark background - it is the
/// window's text, not black.
#[test]
fn an_accent_no_shade_of_which_reads_is_the_text() {
    let mut look = light::tokens(DEFAULT_ACCENT.light);
    look.header = hex(0x101010, 1.0);
    look.text = hex(0x7A7A7A, 1.0);
    fit(&mut look);
    assert_eq!(look.accent_text, look.text);
}
