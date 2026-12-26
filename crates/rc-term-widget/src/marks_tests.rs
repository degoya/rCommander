use iced::Color;

use super::Looks;
use crate::{ColorPalette, theme::Theme};

fn palette(foreground: &str, background: &str, yellow: &str) -> ColorPalette {
    ColorPalette {
        foreground: foreground.into(),
        background: background.into(),
        yellow: yellow.into(),
        ..ColorPalette::default()
    }
}

/// On dark and light palettes, and where the yellow is the background's: both kinds of match
/// read, differ from the terminal's background and from each other, and the frame shows.
#[test]
fn matches_read_on_every_palette() {
    let palettes = [
        ColorPalette::default(),
        palette("#CCCCCC", "#1C1C1C", "#C19C00"),
        palette("#383A42", "#FFFFFF", "#C18401"),
        palette("#657B83", "#FDF6E3", "#B58900"),
        palette("#FFFFFF", "#000000", "#FFFF00"),
        palette("#000000", "#FFFFFF", "#FFFFE0"),
    ];
    for palette in palettes {
        let theme = Theme::new(&palette);
        let looks = Looks::new(&theme);
        let name = &palette.background;
        for look in [looks.current, looks.other] {
            assert!(look.text.relative_contrast(look.fill) >= 4.5, "{name}");
            assert_ne!(look.fill, theme.background(), "{name}");
        }
        assert_ne!(looks.current.fill, looks.other.fill, "{name}");
        assert!(
            looks.frame.relative_contrast(theme.background()) >= 3.0,
            "{name}"
        );
    }
}

#[test]
fn a_theme_s_own_text_colour_stays_where_it_reads() {
    let theme = Theme::new(&palette("#FFFFFF", "#000000", "#C19C00"));
    assert_eq!(Looks::new(&theme).other.text, Color::WHITE);
}
