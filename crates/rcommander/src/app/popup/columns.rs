//! The width of a drawn menu whose entries show keys (RC-120-66): as wide as what stands in it -
//! its widest label, a gap, its widest key.
//!
//! The width is measured, not estimated: [`measured`] shapes the text as the renderer does, in
//! iced's one font system, so it holds for whatever font the interface has. The entries are rCubes'
//! (`popup/menu.rs`), which shorten a label that has no room beside its key.

use iced::{
    Pixels, Size,
    advanced::text::{self, Paragraph as _},
    alignment::Vertical,
};

use super::PADDING;
use crate::theme::{TEXT_SIZE, UI_FONT, ellipsis::visible_lines};

type Paragraph = <iced::Renderer as text::Renderer>::Paragraph;

/// The space between the labels' column and the keys'.
const GAP: f32 = 16.0;
/// The space left and right of an entry's words.
const ROW_PADDING: f32 = 10.0;
/// What the card holds beside the two columns and their gap.
const FRAME: f32 = 2.0 * (PADDING + ROW_PADDING);

/// The columns of a menu: the room of its labels and of its keys.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Columns {
    label: f32,
    /// The widest key; 0 in a menu that shows none.
    key: f32,
}

impl Columns {
    /// The columns of a menu of `entries`, each its label as it is drawn (without an access
    /// key's mark) and its key, empty for none.
    pub fn of<L: AsRef<str>, K: AsRef<str>>(entries: impl IntoIterator<Item = (L, K)>) -> Self {
        let (label, key) =
            entries
                .into_iter()
                .fold((0.0_f32, 0.0_f32), |(label, key), (text, chord)| {
                    (
                        label.max(measured(text.as_ref())),
                        key.max(measured(chord.as_ref())),
                    )
                });
        Self {
            // Whole pixels and one more: what the sums of the layout round away.
            label: label.ceil() + 1.0,
            key: key.ceil(),
        }
    }

    /// The room of the keys with the gap before them.
    fn keys(self) -> f32 {
        if self.key > 0.0 { GAP + self.key } else { 0.0 }
    }

    /// The width of the menu's card.
    pub fn width(self) -> f32 {
        self.label + self.keys() + FRAME
    }
}

/// The width of `text` on one line in the interface font, as drawn. A label is one plain text,
/// or - its access key underlined - a rich one, which is shaped with kerning; the wider counts,
/// so a menu keeps its width while Alt is held.
pub fn measured(text: &str) -> f32 {
    shaped(text, text::Shaping::Auto).max(shaped(text, text::Shaping::Advanced))
}

fn shaped(content: &str, shaping: text::Shaping) -> f32 {
    if content.is_empty() {
        return 0.0;
    }
    let paragraph = Paragraph::with_text(text::Text {
        content: &*visible_lines(content),
        bounds: Size::INFINITE,
        size: Pixels(TEXT_SIZE),
        line_height: text::LineHeight::default(),
        font: UI_FONT,
        align_x: text::Alignment::Default,
        align_y: Vertical::Top,
        shaping,
        wrapping: text::Wrapping::None,
    });
    paragraph.min_bounds().width
}

#[cfg(test)]
#[path = "columns_tests.rs"]
mod tests;
