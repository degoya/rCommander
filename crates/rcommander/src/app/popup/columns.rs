//! The width of a drawn menu whose entries show keys (RC-120-66): as wide as what stands in it -
//! its widest label, a gap, its widest key - and where the card stands.
//!
//! The width is measured, not estimated: [`measured`] shapes the text as the renderer does, in
//! iced's one font system, so it holds for whatever font the interface has. It does not have to
//! be right for the entries to stay readable: in an entry ([`Columns::row`]) the key takes the
//! room it needs first, the label has the rest and is clipped there, so the two never overlap.
//!
//! [`pinned`] keeps the card inside its area: moved left where it would pass the right edge, and
//! only where the area itself is narrower than the card cut to it - then a label too long for
//! its column ends in an ellipsis, the whole of it in a tooltip.

use iced::{
    Alignment, Color, Element, Length, Pixels, Point, Size,
    advanced::text::{self, Paragraph as _},
    alignment::Vertical,
    widget::{Row, container, pin, responsive, row},
};

use super::PADDING;
use crate::{
    app::Message,
    theme::{
        TEXT_SIZE, Tokens, UI_FONT,
        ellipsis::{end_ellipsis_by, visible_lines},
        fit::{self, line},
        mnemonic::{self, Label},
    },
};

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
    /// The labels' room is less than the widest one needs.
    cut: bool,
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
            cut: false,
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

    /// The columns in a card `width` wide: the keys keep their room, the labels lose it.
    pub fn within(self, width: f32) -> Self {
        let room = (width - self.keys() - FRAME).max(0.0);
        Self {
            label: self.label.min(room),
            cut: self.cut || room < self.label,
            ..self
        }
    }

    /// An entry's words: `label`, which draws `text`, and its key at the right edge. A text
    /// longer than the labels' room is drawn in `color` with an ellipsis instead, the whole of
    /// it in a tooltip.
    pub fn row<'a>(
        self,
        text: &str,
        label: impl Into<Element<'a, Message>>,
        key: &str,
        color: Option<Color>,
        tokens: &'static Tokens,
    ) -> Row<'a, Message> {
        let clipped = |label: Element<'a, Message>| container(label).width(Length::Fill).clip(true);
        let label: Element<'a, Message> = match self.shortened(text) {
            Some(short) => {
                let short = clipped(line(short).color_maybe(color).into());
                fit::tip(short, text.to_owned(), tokens)
            }
            None => clipped(label.into()).into(),
        };
        let mut words = row![label]
            .spacing(GAP)
            .padding([0.0, ROW_PADDING])
            .align_y(Alignment::Center);
        if !key.is_empty() {
            words = words.push(line(key.to_owned()).color(tokens.text_secondary));
        }
        words
    }

    /// `text` with an ellipsis at its end where the labels' room is too narrow for it.
    fn shortened(self, text: &str) -> Option<String> {
        (self.cut && measured(text) > self.label)
            .then(|| end_ellipsis_by(text, self.label, measured).into_owned())
    }
}

/// The card `card` makes, `width` wide, with its top-left corner at `at` in the area it is laid
/// out in: moved left to end at the area's right edge, and narrower only where the area is. The
/// card is made for the width it gets.
pub fn pinned<'a>(
    at: Point,
    width: f32,
    card: impl Fn(f32) -> Element<'a, Message> + 'a,
) -> Element<'a, Message> {
    responsive(move |area| {
        let (x, width) = inside(at.x, width, area.width);
        pin(card(width)).x(x).y(at.y).into()
    })
    .into()
}

/// Where a card of `width` wanted at `x` starts in an area `area` wide, and its width there.
fn inside(x: f32, width: f32, area: f32) -> (f32, f32) {
    let width = width.min(area).max(0.0);
    (x.min(area - width).max(0.0), width)
}

/// The width of `text` on one line in the interface font, as drawn. A label is one plain text,
/// or - its access key underlined - a rich one, which is shaped with kerning; the wider counts,
/// so a menu keeps its width while Alt is held.
pub fn measured(text: &str) -> f32 {
    shaped(text, text::Shaping::Auto).max(shaped(text, text::Shaping::Advanced))
}

/// The width of the catalogue label `label` as `theme::layout::caption` draws it now.
pub fn caption_width(label: &str) -> f32 {
    let label = Label::parse(label);
    let rich = mnemonic::shown() && label.letter.is_some();
    let shaping = if rich {
        text::Shaping::Advanced
    } else {
        text::Shaping::Auto
    };
    shaped(&label.text, shaping)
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
