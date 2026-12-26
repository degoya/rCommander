//! The matches of a search in the terminal's colours (RC-130-88): each on a background of its
//! own, the current one on a stronger one with a frame round it, so colour alone never says which
//! it is. The text takes a colour that reads on that background whatever the program chose.

use iced::Color;

use crate::theme::Theme;

/// The least contrast of a match's text (WCAG AA).
const TEXT: f32 = 4.5;
/// The least contrast between the terminal's background and what the matches are tinted with.
const TINT: f32 = 1.5;
/// How much of that colour a match that is not the current one has.
const SHARE: f32 = 0.35;

/// A match's text and background.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Look {
    pub text: Color,
    pub fill: Color,
}

/// How the matches look in one theme.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Looks {
    pub current: Look,
    pub other: Look,
    /// The frame round the current match.
    pub frame: Color,
}

impl Looks {
    pub(crate) fn new(theme: &Theme) -> Self {
        let (text, background) = (theme.foreground(), theme.background());
        let yellow = theme.yellow();
        let strong = if yellow.relative_contrast(background) >= TINT {
            yellow
        } else {
            text
        };
        let look = |fill| Look {
            text: readable(text, fill),
            fill,
        };
        Self {
            current: look(strong),
            other: look(mixed(background, strong, SHARE)),
            frame: text,
        }
    }
}

/// `text` where it reads on `fill`, black or white otherwise, whichever reads better.
fn readable(text: Color, fill: Color) -> Color {
    if text.relative_contrast(fill) >= TEXT {
        text
    } else if Color::BLACK.relative_contrast(fill) >= Color::WHITE.relative_contrast(fill) {
        Color::BLACK
    } else {
        Color::WHITE
    }
}

/// `share` of `over` on `under`.
fn mixed(under: Color, over: Color, share: f32) -> Color {
    let part = |under: f32, over: f32| under + (over - under) * share;
    Color::from_rgb(
        part(under.r, over.r),
        part(under.g, over.g),
        part(under.b, over.b),
    )
}

#[cfg(test)]
#[path = "marks_tests.rs"]
mod tests;
