//! The Saved searches tab (RC-130-75): the list as one stop of the focus ring, the name with Save
//! and Delete, and "Save the start folders too"; and the question before a search is replaced, in
//! the place of the dialog's button row.

use iced::{
    Alignment, Element, Length,
    widget::{Column, Row, column, container, mouse_area, row, scrollable, text_input},
};
use rc_engine::search::SavedSearch;

use crate::{
    app::{
        Message,
        search::{
            SearchDialog,
            saved::{LIST_STOP_ID, SCROLL_ID, SavedMsg, SavedTab, wrap},
        },
    },
    i18n::t,
    theme::{self, Tokens, fit, focus, icon::Icon, layout, settle},
};

/// The rows of the list seen at once; the wheel and the arrows reach the others.
const ROWS: f32 = 5.0;

/// The tab.
pub(super) fn page<'a>(dialog: &'a SearchDialog, tokens: &'static Tokens) -> Element<'a, Message> {
    let saved = &dialog.saved;
    // field-label: captioned_beside gives it its caption
    let name = text_input("", &saved.name)
        .style(theme::text_field)
        .on_input(|name| wrap(SavedMsg::Name(name)))
        .on_submit(wrap(SavedMsg::Save))
        .font(theme::UI_FONT)
        .size(theme::TEXT_SIZE)
        .padding([5, 8]);
    let name = layout::captioned_beside(t!("search.saved_name"), name);
    let chosen = saved.chosen.is_some();
    let actions = row![
        container(name).width(Length::Fill),
        layout::secondary_icon_button(
            Icon::Save,
            t!("search.saved_save"),
            Some(wrap(SavedMsg::Save))
        ),
        layout::secondary_icon_button(
            Icon::Delete,
            t!("search.saved_delete"),
            chosen.then(|| wrap(SavedMsg::Delete))
        ),
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    column![
        layout::caption(t!("search.saved_list"), None),
        list(saved, tokens),
        actions,
        layout::check(t!("search.saved_folders"), saved.folders, true, |on| {
            wrap(SavedMsg::Folders(on))
        }),
    ]
    .spacing(8)
    .into()
}

/// The saved searches, a name each; the arrows move the cursor, which fills the fields.
fn list<'a>(saved: &'a SavedTab, tokens: &'static Tokens) -> Element<'a, Message> {
    let mut lines = Column::new().spacing(1);
    if saved.list.is_empty() {
        lines = lines.push(fit::hint(t!("search.saved_empty"), tokens));
    }
    for (at, search) in saved.list.iter().enumerate() {
        let cursor = saved.chosen == Some(at);
        let name = fit::cut(search.name.clone(), theme::UI_FONT, None, 1, tokens);
        let shown = container(name)
            .padding([0, 6])
            .width(Length::Fill)
            .height(theme::ROW_HEIGHT)
            .align_y(Alignment::Center)
            .clip(true)
            .style(move |_| theme::striped_row(tokens, cursor, true, false, theme::alternate(at)));
        // focus-ring: pointer only (a row of the list, which is one stop of the ring)
        let shown = mouse_area(shown).on_press(wrap(SavedMsg::Choose(at)));
        lines = lines.push(shown);
    }
    let lines = scrollable(lines).id(SCROLL_ID);
    let list = container(lines.width(Length::Fill).height(Length::Fill))
        .padding(1)
        .width(Length::Fill)
        .height(ROWS * (theme::ROW_HEIGHT + 1.0) + 2.0)
        .style(move |_| theme::panel(tokens, true));
    let (previous, next) = saved.neighbours();
    let label = t!("search.saved_list");
    let stop = focus::Stop::choice(
        list,
        label,
        previous.map(|at| wrap(SavedMsg::Walk(at))),
        next.map(|at| wrap(SavedMsg::Walk(at))),
    )
    .id(LIST_STOP_ID);
    layout::keyed(stop, label)
}

/// "A search named ... is saved already": Replace or Cancel, a card of its own so that Tab and
/// the access keys stay on its buttons.
pub(super) fn question<'a>(search: &SavedSearch, tokens: &'static Tokens) -> Element<'a, Message> {
    let ask = t!("search.saved_replace_ask", name = search.name);
    let row = Row::new()
        .push(fit::prose(ask).color(tokens.accent_text))
        .push(layout::primary_icon_button(
            Icon::Save,
            t!("search.saved_replace"),
            Some(wrap(SavedMsg::Replace(true))),
        ))
        .push(layout::secondary_icon_button(
            Icon::Close,
            t!("search.saved_keep"),
            Some(wrap(SavedMsg::Replace(false))),
        ))
        .spacing(layout::BUTTON_SPACING)
        .align_y(Alignment::Center);
    let asked = container(focus::arrows::group(row)).id(theme::DIALOG_ID);
    settle::question(&search.name, asked)
}

#[cfg(test)]
#[path = "saved_tests.rs"]
mod tests;
