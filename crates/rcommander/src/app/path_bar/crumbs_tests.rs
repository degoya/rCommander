use std::path::PathBuf;

use rc_engine::PanelId;

use super::{Cell, ELLIPSIS, Info, button_width, buttons, fit, info_line, separator_width};
use crate::{
    app::Message,
    theme::{UI_FONT, ellipsis::estimate_width, fonts::AreaFont},
};

const SIZE: f32 = 13.0;

/// The interface font as the list font, or a monospaced one.
const PROPORTIONAL: AreaFont = AreaFont {
    font: UI_FONT,
    size: SIZE,
    mono: false,
};
const MONO: AreaFont = AreaFont {
    mono: true,
    ..PROPORTIONAL
};

fn crumbs(names: &[&str]) -> Vec<(String, PathBuf)> {
    let mut so_far = PathBuf::new();
    names
        .iter()
        .map(|name| {
            so_far.push(name);
            ((*name).to_owned(), so_far.clone())
        })
        .collect()
}

fn folder(label: &str, target: &str) -> Cell {
    Cell::Folder {
        label: label.to_owned(),
        target: PathBuf::from(target),
    }
}

/// The room the buttons of `names` take in `font` with their separators.
fn room_in(names: &[&str], font: AreaFont) -> f32 {
    let buttons: f32 = names.iter().map(|name| button_width(name, font)).sum();
    buttons + separator_width(font) * (names.len() - 1) as f32
}

fn room_of(names: &[&str]) -> f32 {
    room_in(names, PROPORTIONAL)
}

fn info(items: usize, free: Option<u64>) -> Info {
    Info {
        items,
        reading: false,
        unconnected: false,
        free,
    }
}

#[test]
fn a_path_that_fits_shows_every_folder_with_its_own_target() {
    let path = crumbs(&["root", "home", "me"]);
    assert_eq!(
        fit(&path, room_of(&["root", "home", "me"]) + 1.0, PROPORTIONAL),
        [
            folder("root", "root"),
            folder("home", "root/home"),
            folder("me", "root/home/me"),
        ]
    );
    assert!(fit(&[], 100.0, PROPORTIONAL).is_empty());
}

#[test]
fn a_long_path_is_cut_at_its_start_and_the_dots_go_to_the_nearest_cut_folder() {
    let path = crumbs(&["root", "home", "me", "docs", "work"]);
    let room = room_of(&[ELLIPSIS, "docs", "work"]) + 1.0;
    assert_eq!(
        fit(&path, room, PROPORTIONAL),
        [
            Cell::Cut {
                target: PathBuf::from("root/home/me"),
            },
            folder("docs", "root/home/me/docs"),
            folder("work", "root/home/me/docs/work"),
        ]
    );
}

#[test]
fn only_as_many_folders_are_cut_as_it_takes() {
    let path = crumbs(&["root", "home", "me", "docs", "work"]);
    let room = room_of(&[ELLIPSIS, "me", "docs", "work"]) + 1.0;
    let cells = fit(&path, room, PROPORTIONAL);
    assert_eq!(cells.len(), 4);
    assert_eq!(
        cells[0],
        Cell::Cut {
            target: PathBuf::from("root/home"),
        }
    );
    let barely_less = room_of(&[ELLIPSIS, "me", "docs", "work"]) - 1.0;
    assert_eq!(fit(&path, barely_less, PROPORTIONAL).len(), 3);
}

#[test]
fn a_last_name_too_wide_is_shortened_in_the_middle_and_keeps_its_target() {
    let long = "a_very_long_folder_name_that_does_not_fit_anywhere";
    let path = crumbs(&["root", "home", long]);
    let room = room_of(&[ELLIPSIS, "abcdefghijklmnop"]);
    let cells = fit(&path, room, PROPORTIONAL);
    let [
        Cell::Cut { target },
        Cell::Folder {
            label,
            target: last,
        },
    ] = &cells[..]
    else {
        panic!("a cut and one folder, got {cells:?}");
    };
    assert_eq!(target, &PathBuf::from("root/home"));
    assert_eq!(last, &PathBuf::from(format!("root/home/{long}")));
    assert!(
        label.starts_with("a_ve") && label.ends_with("ywhere"),
        "{label}"
    );
    assert!(label.contains(ELLIPSIS) && label.len() < long.len());
    assert!(
        button_width(label, PROPORTIONAL)
            + button_width(ELLIPSIS, PROPORTIONAL)
            + separator_width(PROPORTIONAL)
            <= room
    );
}

#[test]
fn a_single_long_name_is_shortened_without_dots_in_front() {
    let long = "x".repeat(80);
    let cells = fit(&crumbs(&[long.as_str()]), 100.0, PROPORTIONAL);
    let [Cell::Folder { label, target }] = &cells[..] else {
        panic!("one folder, got {cells:?}");
    };
    assert_eq!(target, &PathBuf::from(&long));
    assert!(label.contains(ELLIPSIS) && label.len() < long.len());
    assert!(button_width(label, PROPORTIONAL) <= 100.0);
}

#[test]
fn a_monospaced_list_font_measures_narrow_letters_at_its_own_width() {
    let names = ["root", "iiii", "llll", "iiil"];
    let path = crumbs(&names);
    let mono = room_in(&names, MONO);
    assert!(room_of(&names) < mono - 20.0, "narrow letters are narrower");
    assert_eq!(fit(&path, mono + 1.0, MONO).len(), 4);
    // The proportional estimate would still show all four here.
    let cells = fit(&path, mono - 1.0, MONO);
    assert!(matches!(cells[0], Cell::Cut { .. }), "{cells:?}");
    assert!(
        cells
            .iter()
            .filter(|cell| matches!(cell, Cell::Folder { .. }))
            .count()
            < 4
    );
    let all = fit(&path, mono - 1.0, PROPORTIONAL);
    assert!(all.iter().all(|cell| matches!(cell, Cell::Folder { .. })));
}

#[test]
fn a_last_name_is_shortened_by_the_list_font_s_width() {
    let long = "i".repeat(60);
    let path = crumbs(&[long.as_str()]);
    let room = 150.0;
    for font in [PROPORTIONAL, MONO] {
        let cells = fit(&path, room, font);
        let [Cell::Folder { label, .. }] = &cells[..] else {
            panic!("one folder, got {cells:?}");
        };
        assert!(button_width(label, font) <= room, "{font:?}: {label}");
    }
    let mono = fit(&path, room, MONO);
    let proportional = fit(&path, room, PROPORTIONAL);
    let (Cell::Folder { label: m, .. }, Cell::Folder { label: p, .. }) =
        (&mono[0], &proportional[0])
    else {
        panic!("folders");
    };
    assert!(m.chars().count() < p.chars().count(), "{m} / {p}");
}

#[test]
fn the_buttons_carry_their_targets_and_the_row_s_rest_edits_the_path() {
    let path = crumbs(&["root", "home", "me"]);
    let side = PanelId::Right;
    let (cells, filler) = buttons(&path, 10_000.0, PROPORTIONAL, side);
    let wanted = [
        ("root", "root"),
        ("home", "root/home"),
        ("me", "root/home/me"),
    ];
    assert_eq!(cells.len(), 3);
    for ((label, press), (name, target)) in cells.iter().zip(wanted) {
        assert_eq!(label, name);
        assert!(
            matches!(press, Message::PathSegment(panel, to)
                if *panel == side && to == &PathBuf::from(target)),
            "{label}: {press:?}"
        );
    }
    assert!(matches!(filler, Message::EditPath(panel) if panel == side));
    let (cut, _) = buttons(&path, room_of(&[ELLIPSIS, "me"]) + 1.0, PROPORTIONAL, side);
    assert_eq!(cut[0].0, ELLIPSIS);
    assert!(
        matches!(&cut[0].1, Message::PathSegment(_, to) if to == &PathBuf::from("root/home")),
        "{:?}",
        cut[0].1
    );
}

#[test]
fn a_very_small_or_empty_room_still_gives_the_last_folder() {
    let path = crumbs(&["root", "home", "me"]);
    for width in [0.0, 1.0, 12.0, -5.0] {
        let cells = fit(&path, width, PROPORTIONAL);
        let Some(Cell::Folder { target, .. }) = cells.last() else {
            panic!("the last folder at {width}: {cells:?}");
        };
        assert_eq!(target, &PathBuf::from("root/home/me"));
        assert!(cells.len() <= 2, "{width}: {cells:?}");
    }
    let (cells, filler) = buttons(&path, 0.0, PROPORTIONAL, PanelId::Left);
    assert!(!cells.is_empty());
    assert!(matches!(filler, Message::EditPath(PanelId::Left)));
}

#[test]
fn the_line_gives_the_count_and_the_free_space() {
    let wide = 1000.0;
    assert_eq!(
        info_line(info(6, Some(15 * 1024 * 1024 * 1024)), wide, SIZE),
        "6 items, 15 GiB available"
    );
    assert_eq!(info_line(info(1, None), wide, SIZE), "1 item");
    assert_eq!(info_line(info(0, None), wide, SIZE), "0 items");
    assert_eq!(info_line(info(1234, None), wide, SIZE), "1,234 items");
}

#[test]
fn a_listing_still_arriving_says_so_and_leaves_the_free_space_out() {
    let partial = Info {
        items: 120,
        reading: true,
        unconnected: false,
        free: Some(15 * 1024 * 1024 * 1024),
    };
    assert_eq!(
        info_line(partial, 1000.0, SIZE),
        "Reading the folder: 120 entries so far"
    );
    let done = Info {
        reading: false,
        ..partial
    };
    assert_eq!(info_line(done, 1000.0, SIZE), "120 items, 15 GiB available");
}

#[test]
fn a_narrow_line_keeps_the_count_alone_and_a_narrower_one_shortens_it() {
    let free = Some(15 * 1024 * 1024 * 1024);
    let full = info_line(info(6, free), 1000.0, SIZE);
    let count = info_line(info(6, None), 1000.0, SIZE);
    let room = estimate_width(&full, SIZE);
    assert_eq!(info_line(info(6, free), room, SIZE), full);
    assert_eq!(info_line(info(6, free), room - 1.0, SIZE), count);
    assert_eq!(
        info_line(info(6, free), estimate_width(&count, SIZE) + 0.5, SIZE),
        count
    );
    let narrow = estimate_width(&count, SIZE) - 8.0;
    let squeezed = info_line(info(6, free), narrow, SIZE);
    assert!(squeezed.contains(ELLIPSIS));
    assert!(estimate_width(&squeezed, SIZE) <= narrow, "{squeezed}");
    assert!(estimate_width(&squeezed, SIZE) < estimate_width(&count, SIZE));
}
