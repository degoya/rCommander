use rc_engine::settings::themes::BUILTIN_THEMES;

use super::{follows_system_accent, look, name};
use crate::theme::{
    colours::{MIN_CONTRAST, contrast, low_contrast, over},
    hex, page_entry,
    status::{MIN_BORDER_CONTRAST, backgrounds},
    system::DEFAULT_ACCENT,
};

/// The engine's catalogue and the window's looks are one list: every built-in theme this system
/// offers has its look, its name and its mode, and none more.
#[test]
fn every_builtin_of_the_engine_has_its_look() {
    for theme in BUILTIN_THEMES.iter().filter(|theme| theme.available()) {
        let accent = if theme.dark {
            DEFAULT_ACCENT.dark
        } else {
            DEFAULT_ACCENT.light
        };
        let tokens = look(theme.id, accent).unwrap_or_else(|| panic!("{} has no look", theme.id));
        assert_eq!(tokens.dark, theme.dark, "{}", theme.id);
        assert!(name(theme.id).is_some(), "{}", theme.id);
    }
    assert!(look("own-1", DEFAULT_ACCENT.light).is_none());
    assert!(look("neon", DEFAULT_ACCENT.light).is_none());
    assert!(follows_system_accent("fluent-dark"));
    assert!(!follows_system_accent("nord-dark"));
}

/// Every built-in look passes the Themes tab's check - the lists, the window's text, the terminal
/// - and its syntax colours read at 4.5:1 on its surface (WCAG AA for text).
#[test]
fn every_builtin_passes_the_contrast_check() {
    for theme in BUILTIN_THEMES.iter().filter(|theme| theme.available()) {
        let accent = if theme.dark {
            DEFAULT_ACCENT.dark
        } else {
            DEFAULT_ACCENT.light
        };
        let tokens = look(theme.id, accent).expect("a look");
        let low = low_contrast(&tokens);
        assert!(low.is_empty(), "{}: {low:?}", theme.id);
        let s = tokens.syntax;
        for (class, colour) in [
            ("keyword", s.keyword),
            ("key", s.key),
            ("string", s.string),
            ("number", s.number),
            ("literal", s.literal),
            ("comment", s.comment),
            ("punctuation", s.punctuation),
            ("operator", s.operator),
            ("type_name", s.type_name),
            ("function", s.function),
            ("invalid", s.invalid),
        ] {
            let ratio = contrast(colour, tokens.surface);
            assert!(
                ratio >= MIN_CONTRAST,
                "{} syntax.{class}: {ratio:.2}:1",
                theme.id
            );
        }
        assert_ne!(s.string, s.number, "{}", theme.id);
    }
}

/// RC-130-90: the focus ring, drawn in the text colour 2 px beside its control, reads at 3:1 - WCAG
/// 1.4.11 for a control's state - on every fill a dialog's controls stand on, in every look.
#[test]
fn every_builtin_shows_the_focus_ring() {
    for theme in BUILTIN_THEMES.iter().filter(|theme| theme.available()) {
        let accent = if theme.dark {
            DEFAULT_ACCENT.dark
        } else {
            DEFAULT_ACCENT.light
        };
        let tokens = look(theme.id, accent).expect("a look");
        let ring = crate::theme::iced_theme(&tokens).palette().text;
        for (on, fill) in [
            ("surface", tokens.surface),
            ("window", tokens.window),
            ("header", tokens.header),
        ] {
            let ratio = contrast(ring, fill);
            assert!(
                ratio >= MIN_BORDER_CONTRAST,
                "{} {on}: {ratio:.2}:1",
                theme.id
            );
        }
    }
}

/// RC-110-77: every pair the audit measured, from every built-in look's tokens - danger, warning
/// and success at 4.5:1 on the window, the surface, the header and the lists; the fields' border
/// at 3:1 on each of them; the inactive panel's cursor outline at 3:1 on the list and on the
/// cursor's own fill.
#[test]
fn every_builtin_reads_its_status_its_fields_and_its_inactive_cursor() {
    for theme in BUILTIN_THEMES.iter().filter(|theme| theme.available()) {
        let accent = if theme.dark {
            DEFAULT_ACCENT.dark
        } else {
            DEFAULT_ACCENT.light
        };
        let tokens = look(theme.id, accent).expect("a look");
        let status = tokens.status;
        for back in backgrounds(&tokens) {
            for (what, colour) in [
                ("danger", status.danger),
                ("warning", status.warning),
                ("success", status.success),
            ] {
                let ratio = contrast(colour, back);
                assert!(ratio >= MIN_CONTRAST, "{} {what}: {ratio:.2}:1", theme.id);
            }
            let ratio = contrast(status.field, back);
            assert!(
                ratio >= MIN_BORDER_CONTRAST,
                "{} field border: {ratio:.2}:1",
                theme.id
            );
        }
        let list = tokens.list_fill;
        for back in [list, over(tokens.cursor_fill_inactive, list)] {
            let ratio = contrast(tokens.cursor_outline_inactive, back);
            assert!(
                ratio >= MIN_BORDER_CONTRAST,
                "{} inactive cursor outline: {ratio:.2}:1",
                theme.id
            );
        }
    }
}

/// The palette themes bring their own terminal colours, which differ from Fluent's, in both
/// modes.
#[test]
fn the_palette_themes_have_their_terminals() {
    let fluent_light = look("fluent-light", DEFAULT_ACCENT.light).expect("fluent");
    let fluent_dark = look("fluent-dark", DEFAULT_ACCENT.dark).expect("fluent");
    for family in [
        "solarized",
        "nord",
        "gruvbox",
        "dracula",
        "catppuccin",
        "tokyo-night",
        "everforest",
        "rose-pine",
        "kanagawa",
        "ayu",
        "slate",
        "midnight",
        "oled",
        "sand",
    ] {
        let light = look(&format!("{family}-light"), DEFAULT_ACCENT.light).expect("a look");
        let dark = look(&format!("{family}-dark"), DEFAULT_ACCENT.dark).expect("a look");
        assert!(!light.dark && dark.dark, "{family}");
        assert_ne!(light.terminal, fluent_light.terminal, "{family}");
        assert_ne!(dark.terminal, fluent_dark.terminal, "{family}");
        assert!(
            !follows_system_accent(&format!("{family}-dark")),
            "{family}"
        );
    }
    let solarized = look("solarized-dark", DEFAULT_ACCENT.dark).expect("solarized");
    assert_eq!(
        solarized.terminal.background,
        iced::Color::from_rgb8(0x00, 0x2b, 0x36)
    );
    let dracula = look("dracula-dark", DEFAULT_ACCENT.dark).expect("dracula");
    assert_eq!(
        dracula.terminal.background,
        iced::Color::from_rgb8(0x28, 0x2a, 0x36)
    );
}

/// RC-120-67, RC-130-109: Slate and the designs of rCubes read at 4.5:1 on every fill of a list row, as the rows are drawn: a row
/// without a mark in the cursor's or the list's text with its other columns in the secondary one,
/// a marked row in the marked colour whatever fill it has (`chrome.rs`), and the accent on the
/// active cursor's fill (the chosen page of a dialog).
#[test]
fn slate_and_the_shared_designs_read_on_every_fill_of_a_row() {
    for id in [
        "slate-light",
        "slate-dark",
        "midnight-light",
        "midnight-dark",
        "oled-light",
        "oled-dark",
        "sand-light",
        "sand-dark",
    ] {
        let tokens = look(id, DEFAULT_ACCENT.light).expect("a look");
        let check = |what: &str, text: iced::Color, fill: iced::Color| {
            let ratio = contrast(text, over(fill, tokens.list_fill));
            assert!(ratio >= MIN_CONTRAST, "{id} {what}: {ratio:.2}:1");
        };
        for (cursor, active, selected, alternate) in [
            (true, true, false, false),
            (true, false, false, false),
            (true, true, true, false),
            (true, false, true, false),
            (false, false, true, false),
            (false, false, false, true),
            (false, false, false, false),
        ] {
            let row = format!("cursor {cursor}, active {active}, selected {selected}");
            let style =
                crate::theme::chrome::striped_row(&tokens, cursor, active, selected, alternate);
            let fill = match style.background {
                Some(iced::Background::Color(fill)) => fill,
                _ => tokens.list_fill,
            };
            check(&row, style.text_color.expect("a row's text"), fill);
            if !selected {
                check(&format!("{row}, columns"), tokens.list_text_secondary, fill);
            }
        }
        check("marked on the list", tokens.marked, tokens.list_fill);
        check("marked on the stripe", tokens.marked, tokens.stripe_fill);
        check(
            "accent on the cursor",
            tokens.accent_text,
            tokens.cursor_fill,
        );
        assert_ne!(tokens.marked, tokens.cursor_text, "{id}");
    }
}

/// RC-110-78: every built-in look draws a text field's placeholder at 4.5:1 on the field, where
/// iced's own grey fell to 2.95:1; a disabled field keeps iced's look.
#[test]
fn every_builtin_draws_a_readable_placeholder() {
    use iced::{Background, widget::text_input::Status};

    for theme in BUILTIN_THEMES.iter().filter(|theme| theme.available()) {
        let accent = if theme.dark {
            DEFAULT_ACCENT.dark
        } else {
            DEFAULT_ACCENT.light
        };
        let tokens = look(theme.id, accent).expect("a look");
        let drawn = crate::theme::iced_theme(&tokens);
        for state in [
            Status::Active,
            Status::Hovered,
            Status::Focused { is_hovered: false },
        ] {
            let style = crate::theme::text_field(&drawn, state);
            let Background::Color(field) = style.background else {
                panic!("{}: a field of one colour", theme.id);
            };
            let ratio = contrast(style.placeholder, field);
            assert!(
                ratio >= MIN_CONTRAST,
                "{} placeholder: {ratio:.2}:1",
                theme.id
            );
        }
        let disabled = crate::theme::text_field(&drawn, Status::Disabled);
        assert_eq!(
            disabled,
            iced::widget::text_input::default(&drawn, Status::Disabled)
        );
    }
}

/// The shield of a tab with files as root (RC-120-78) reads on the tab as it is, shown and under the pointer, in every built-in theme: at
/// least 3 to 1, what WCAG asks of a symbol.
#[test]
fn the_shield_reads_on_a_tab_in_every_theme() {
    for theme in BUILTIN_THEMES.iter().filter(|theme| theme.available()) {
        for accent in [DEFAULT_ACCENT.light, DEFAULT_ACCENT.dark] {
            let tokens = look(theme.id, accent).expect("a look");
            let hovered = over(tokens.cursor_fill_inactive, tokens.window);
            for back in [tokens.window, tokens.surface, hovered] {
                let ratio = contrast(tokens.status.danger, back);
                assert!(ratio >= 3.0, "{}: {ratio} on {back:?}", theme.id);
            }
        }
    }
}

/// The accents macOS offers (`system.rs`), the light and the dark look's shade of each; beside
/// Windows' default blue the system accents a look is drawn with.
const MAC_ACCENTS: [(u32, u32); 8] = [
    (0x8C8C8C, 0x989898),
    (0xE0383E, 0xFF5257),
    (0xF7821B, 0xF7821B),
    (0xFCB827, 0xFFC600),
    (0x62BA46, 0x62BA46),
    (0x953D96, 0xA550A7),
    (0xF74F9E, 0xF74F9E),
    (0x007AFF, 0x0A84FF),
];

/// RC-130-45: the accent as text - the active path, a link, a result - reads at 4.5:1 on the
/// window, the surface, the header, the lists and the rows of every built-in look, with every
/// accent the system offers; so does the chosen entry of a page list on its fill. The accent
/// itself, the colour of fills and borders, stays the theme's.
#[test]
fn every_builtin_reads_its_accent_as_text() {
    for theme in BUILTIN_THEMES.iter().filter(|theme| theme.available()) {
        let offered =
            MAC_ACCENTS.map(|(light, dark)| hex(if theme.dark { dark } else { light }, 1.0));
        let default = if theme.dark {
            DEFAULT_ACCENT.dark
        } else {
            DEFAULT_ACCENT.light
        };
        for accent in offered.into_iter().chain([default]) {
            let tokens = look(theme.id, accent).expect("a look");
            if follows_system_accent(theme.id) {
                assert_eq!(tokens.accent, accent, "{}", theme.id);
            }
            let rows = [
                tokens.stripe_fill,
                tokens.selected_fill,
                tokens.cursor_fill_inactive,
            ];
            // Classic's dark cursor is a mid cyan on which no cyan reads: its rows' signs stay
            // as they are, the page list takes the cursor's text.
            let cursor = (theme.id != "classic-dark").then_some(tokens.cursor_fill);
            let rows = rows
                .into_iter()
                .chain(cursor)
                .map(|fill| over(fill, tokens.list_fill));
            for back in backgrounds(&tokens).into_iter().chain(rows) {
                let ratio = contrast(tokens.accent_text, back);
                assert!(
                    ratio >= MIN_CONTRAST,
                    "{} with {accent:?}: {ratio:.2}:1 on {back:?}",
                    theme.id
                );
            }
            let entry = page_entry(&tokens, true, iced::widget::button::Status::Active);
            let ratio = contrast(entry.text_color, over(tokens.cursor_fill, tokens.surface));
            assert!(ratio >= MIN_CONTRAST, "{} page: {ratio:.2}:1", theme.id);
        }
    }
}
