//! Drawing Ctrl+F12's dialog (RC-100-92): the mask, the saved filters as one stop of the focus
//! ring, the name with Save, Rename and Delete, a failure, the keys, and the button row OK,
//! Cancel. Every control is a stop of the ring.

use iced::{
    Alignment, Element, Length,
    widget::{Column, column, container, mouse_area, row, scrollable},
};
use rcubes::{focus::Marked, input};

pub use super::file_filter::MASK_FIELD;
use super::file_filter::{FileFilterDialog, FilterMsg, LIST_STOP_ID, NAME_FIELD, wrap};
use crate::{
    app::Message,
    i18n::{error_text, t},
    theme::{self, Tokens, fit, focus, icon::Icon, layout},
};

/// The card's height over the main window.
const CARD_HEIGHT: f32 = 420.0;

/// The dialog's title.
pub fn title() -> &'static str {
    t!("file_filter.title")
}

/// A one-line text field of the dialog's look.
fn field<'a>(label: &str, value: &'a str) -> input::Field<'a, Message> {
    // field-label: each call stands beside its caption (`layout::captioned_beside`)
    input::field(Marked::parse(label), value).look(theme::cubes::field())
}

/// The dialog's content: its window's whole, or the card's body.
pub fn body<'a>(dialog: &'a FileFilterDialog, tokens: &'static Tokens) -> Element<'a, Message> {
    let mask = layout::captioned_beside(
        t!("prompt.file_filter"),
        field(t!("prompt.file_filter"), &dialog.mask)
            .id(MASK_FIELD)
            .on_input(|mask| wrap(FilterMsg::Mask(mask)))
            .on_submit(wrap(FilterMsg::Ok)),
    );
    let name = layout::captioned_beside(
        t!("file_filter.name"),
        field(t!("file_filter.name"), &dialog.name)
            .id(NAME_FIELD)
            .on_input(|name| wrap(FilterMsg::Name(name)))
            .on_submit(wrap(FilterMsg::Save)),
    );
    let chosen = dialog.chosen.is_some();
    let actions = row![
        container(name).width(Length::Fill),
        layout::secondary_icon_button(
            Icon::Save,
            t!("file_filter.save"),
            Some(wrap(FilterMsg::Save))
        ),
        layout::secondary_icon_button(
            Icon::Rename,
            t!("file_filter.rename"),
            chosen.then(|| wrap(FilterMsg::Rename))
        ),
        layout::secondary_icon_button(
            Icon::Delete,
            t!("file_filter.delete"),
            chosen.then(|| wrap(FilterMsg::Delete))
        ),
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    let mut content = column![
        mask,
        layout::caption(t!("file_filter.saved"), None),
        saved_list(dialog, tokens),
        actions,
    ]
    .spacing(8)
    .height(Length::Fill);
    if let Some(code) = dialog.note {
        content = content.push(fit::prose(error_text(code)).color(tokens.status.danger));
    }
    let ok = layout::primary_icon_button(
        Icon::Confirm,
        t!("file_filter.ok"),
        Some(wrap(FilterMsg::Ok)),
    );
    let cancel = layout::secondary_icon_button(
        Icon::Close,
        t!("file_filter.cancel"),
        Some(wrap(FilterMsg::Cancel)),
    );
    content
        .push(fit::help_line(t!("file_filter.keys"), tokens))
        .push(layout::button_row(Some(ok), [cancel], []))
        .into()
}

/// The dialog as a card over the main window.
pub fn overlay<'a>(dialog: &'a FileFilterDialog, tokens: &'static Tokens) -> Element<'a, Message> {
    let content = container(body(dialog, tokens)).height(CARD_HEIGHT);
    Message::overlay(title(), content, layout::MEDIUM_DIALOG_WIDTH, tokens)
}

/// The saved filters, a row each - the name, the mask -, as one stop of the ring whose arrows
/// move the cursor; the caption's access key gives it the ring.
fn saved_list<'a>(dialog: &'a FileFilterDialog, tokens: &'static Tokens) -> Element<'a, Message> {
    let mut lines = Column::new().spacing(1);
    if dialog.saved.is_empty() {
        lines = lines.push(fit::hint(t!("file_filter.empty"), tokens));
    }
    for (at, filter) in dialog.saved.iter().enumerate() {
        let cursor = dialog.chosen == Some(at);
        let line = row![
            fit::cut(filter.name.clone(), theme::UI_FONT, None, 1, tokens),
            fit::cut(
                filter.mask.clone(),
                theme::UI_FONT,
                Some(tokens.text_secondary),
                2,
                tokens
            ),
        ]
        .spacing(12)
        .align_y(Alignment::Center);
        let shown = container(line)
            .padding([0, 6])
            .width(Length::Fill)
            .height(theme::ROW_HEIGHT)
            .align_y(Alignment::Center)
            .clip(true)
            .style(move |_| theme::striped_row(tokens, cursor, true, false, theme::alternate(at)));
        // focus-ring: pointer only (a row of the list, which is one stop of the ring)
        let shown = mouse_area(shown)
            .on_press(wrap(FilterMsg::Choose(at)))
            .on_double_click(wrap(FilterMsg::Take(at)));
        lines = lines.push(shown);
    }
    let list = container(scrollable(lines).width(Length::Fill).height(Length::Fill))
        .padding(1)
        .width(Length::Fill)
        .height(Length::Fill)
        .style(move |_| theme::panel(tokens, true));
    let (previous, next) = dialog.neighbours();
    let label = t!("file_filter.saved");
    let stop = focus::Stop::choice(
        list,
        label,
        previous.map(|at| wrap(FilterMsg::Choose(at))),
        next.map(|at| wrap(FilterMsg::Choose(at))),
    )
    .id(LIST_STOP_ID);
    layout::keyed(stop, label)
}
