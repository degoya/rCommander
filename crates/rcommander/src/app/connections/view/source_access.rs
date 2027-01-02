//! The page of the secret sources that need an address (RC-130-11): the sources on the left, each
//! a button that shows its form; the form on the right - address, the person's approval, one
//! hidden field per slot of the plugin - with what the last test found. A stored value is never
//! shown, only that one is stored.

use iced::{
    Element, Length,
    widget::{Column, column, container, row, scrollable},
};
use rc_vault::SecretString;

use super::{Actions, field, hint, label, sources::state_label};
use crate::{
    app::{
        Message,
        connections::{
            ConnectionManager,
            source_access::{SourceAccessMsg, SourceAccessPage, msg},
        },
    },
    i18n::t,
    theme::{self, Tokens, fit, icon::Icon, layout},
};

/// The width of the labels in front of the fields.
const LABEL_WIDTH: f32 = 150.0;

pub(super) fn page<'a>(
    manager: &'a ConnectionManager,
    page: &'a SourceAccessPage,
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    let mut list = Column::new().spacing(4);
    for info in manager.addressed_sources() {
        let name: &'a str = info.name.as_str();
        list = list.push(layout::secondary_button(
            name,
            (!page.busy).then(|| msg(SourceAccessMsg::Pick(info.source.clone()))),
        ));
    }
    let side = column![
        label(t!("source_access.title")).font(theme::UI_FONT_STRONG),
        hint(t!("source_access.help"), tokens),
        scrollable(list).height(Length::Fill),
    ]
    .spacing(10);
    row![
        container(side)
            .width(Length::FillPortion(2))
            .height(Length::Fill),
        container(scrollable(form(page, tokens)))
            .width(Length::FillPortion(3))
            .height(Length::Fill),
    ]
    .spacing(16)
    .height(Length::Fill)
    .into()
}

/// One labelled line of the form.
fn line<'a>(title: &'a str, control: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    layout::label_row(LABEL_WIDTH, label(title), control)
}

fn form<'a>(page: &'a SourceAccessPage, tokens: &'static Tokens) -> Element<'a, Message> {
    let mut lines = Column::new().spacing(8);
    if let Some(access) = &page.access {
        lines = lines
            .push(label(access.name.as_str()).font(theme::UI_FONT_STRONG))
            .push(line(
                t!("source_access.address"),
                field(
                    t!("source_access.address"),
                    t!("source_access.address_hint"),
                    &page.address,
                )
                .on_input(|address| msg(SourceAccessMsg::Address(address))),
            ))
            .push(layout::check(
                t!("source_access.approve"),
                page.approved,
                !page.busy,
                |on| msg(SourceAccessMsg::Approve(on)),
            ));
        for slot in &access.slots {
            let placeholder = if access.stored.contains(slot) {
                t!("connections.secret_stored")
            } else {
                t!("connections.secret_none")
            };
            let name = slot.clone();
            lines = lines.push(line(
                slot.as_str(),
                field(slot, placeholder, page.typed(slot))
                    .secret()
                    .on_input(move |typed| {
                        msg(SourceAccessMsg::Typed(
                            name.clone(),
                            SecretString::from(typed),
                        ))
                    }),
            ));
        }
        lines = lines.push(hint(t!("source_access.secret_hint"), tokens));
    }
    if let Some(state) = &page.tested {
        lines = lines.push(fit::prose(t!(
            "source_access.tested",
            state = state_label(state)
        )));
    }
    if let Some(error) = &page.error {
        lines = lines.push(fit::prose(error.as_str()).color(tokens.status.danger));
    }
    lines.into()
}

/// Remove, Back, Test and Save, beside Close in the card's row of buttons.
pub(super) fn actions<'a>(page: &SourceAccessPage) -> Actions<'a> {
    Actions {
        left: vec![layout::secondary_icon_button(
            Icon::Delete,
            t!("source_access.remove"),
            page.can_remove().then(|| msg(SourceAccessMsg::Remove)),
        )],
        right: vec![
            layout::secondary_icon_button(
                Icon::Back,
                t!("source_access.back"),
                Some(msg(SourceAccessMsg::Back)),
            ),
            layout::secondary_icon_button(
                Icon::Test,
                t!("source_access.test"),
                page.can_test().then(|| msg(SourceAccessMsg::Test)),
            ),
            layout::primary_icon_button(
                Icon::Save,
                t!("source_access.save"),
                page.can_save().then(|| msg(SourceAccessMsg::Save)),
            ),
        ],
    }
}
