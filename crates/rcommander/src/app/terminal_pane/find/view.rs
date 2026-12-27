//! The bar of the search in a terminal, a small card in the corner of the terminal it lies over
//! (`docs/design-panels.md`, The search in a terminal).

use iced::{
    Alignment, Element, Length,
    alignment::{Horizontal, Vertical},
    widget::{Space, column, container, opaque, row, text_input},
};
use rc_engine::TermId;
use rc_term::SearchStatus;

use super::{FIELD_ID, FindBar, FindMsg, Typed, wrap};
use crate::{
    app::{App, Message},
    i18n::t,
    theme::{self, Tokens, fit, icon::Icon, layout},
};

/// The card's width; a narrower terminal makes it narrower.
const WIDTH: f32 = 420.0;
/// The space between the card and the terminal's edges.
const MARGIN: f32 = 8.0;

impl App {
    /// The bar over `terminal`, when it is open there.
    pub(in crate::app) fn find_bar(
        &self,
        terminal: TermId,
        tokens: &'static Tokens,
    ) -> Option<Element<'_, Message>> {
        let bar = self.terms.find.bar.as_ref()?;
        // An open prompt has the keys: its card takes Tab, not this one (RC-130-92).
        let keyed = self.prompt.is_none();
        (bar.terminal == terminal).then(|| layer(bar, keyed, tokens))
    }
}

/// The card in the terminal's corner. It takes the clicks on it; beside it they are the
/// terminal's.
fn layer<'a>(bar: &'a FindBar, keyed: bool, tokens: &'static Tokens) -> Element<'a, Message> {
    // Marked as a dialog card: Tab walks its focus ring (`app/field_walk.rs`). Its labels have no
    // access keys: Alt with a letter is the program's while the terminal has the keyboard.
    let card = container(card(bar, tokens))
        .padding(MARGIN)
        .max_width(WIDTH)
        .style(move |_| theme::dialog(tokens));
    let card = if keyed {
        card.id(theme::DIALOG_ID)
    } else {
        card
    };
    let edge = if bar.at_bottom() {
        Vertical::Bottom
    } else {
        Vertical::Top
    };
    container(opaque(card))
        .width(Length::Fill)
        .height(Length::Fill)
        .padding(MARGIN)
        .align_x(Horizontal::Right)
        .align_y(edge)
        .into()
}

fn card<'a>(bar: &'a FindBar, tokens: &'static Tokens) -> Element<'a, Message> {
    // Without `on_submit`, Enter and Shift+Enter come to the window as keys.
    let field = text_input("", &bar.text)
        .style(theme::text_field)
        .id(FIELD_ID)
        .on_input(|text| wrap(FindMsg::Input(Typed(text))))
        .font(theme::UI_FONT)
        .size(theme::TEXT_SIZE)
        .padding([4, 8]);
    let found = bar.search.as_ref().filter(|_| bar.status.count > 0);
    let go = |back| found.map(|_| wrap(FindMsg::Go { back }));
    let first = row![
        container(layout::captioned_beside(t!("terminal.find.field"), field)).width(Length::Fill),
        layout::glyph_button(
            Icon::Close,
            t!("terminal.find.close"),
            Some(wrap(FindMsg::Close)),
            tokens,
        ),
    ];
    let words = bar.search.as_ref().map(|_| state(&bar.status));
    let second = row![
        layout::check(t!("terminal.find.case"), bar.case_sensitive, true, |on| {
            wrap(FindMsg::Case(on))
        },),
        Space::new().width(Length::Fill),
        fit::line(words.unwrap_or_default()).color(tokens.text_secondary),
        layout::glyph_button(Icon::MoveUp, t!("terminal.find.previous"), go(true), tokens),
        layout::glyph_button(Icon::MoveDown, t!("terminal.find.next"), go(false), tokens),
    ];
    column![
        first.spacing(8).align_y(Alignment::Center),
        second.spacing(8).align_y(Alignment::Center),
    ]
    .spacing(6)
    .into()
}

/// The count in words. A `+` behind it: further up are more matches, which are not kept.
pub(super) fn state(status: &SearchStatus) -> String {
    let current = status.current.unwrap_or(0);
    match (status.count, status.more, status.complete) {
        (0, _, false) => t!("terminal.find.searching").to_owned(),
        (0, _, true) => t!("terminal.find.none").to_owned(),
        (total, false, _) => t!("terminal.find.place", current = current, total = total),
        (total, true, _) => t!("terminal.find.place_more", current = current, total = total),
    }
}
