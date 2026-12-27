//! Drawing the dialog before a check of server files or of an archive: where the files are read
//! from, the archives' checkbox, one button row.

use iced::{Element, widget::Column};

use super::{ScanMsg, StartDialog, wrap};
use crate::{
    app::Message,
    i18n::{error_text, t},
    theme::{Tokens, fit, icon::Icon, layout},
};

/// The dialog's title.
pub fn title() -> &'static str {
    t!("scan.start.title")
}

/// The dialog's content: its window's whole, or the card's body.
pub fn body<'a>(dialog: &'a StartDialog, tokens: &'static Tokens) -> Element<'a, Message> {
    let mut content = Column::new().spacing(12);
    if let Some(place) = &dialog.place {
        content = content.push(fit::prose(t!("scan.start.remote", place = place)));
    }
    if let Some(on) = dialog.archives {
        content = content
            .push(layout::check(t!("scan.start.archives"), on, true, |on| {
                wrap(ScanMsg::Archives(on))
            }))
            .push(fit::help_line(t!("scan.start.archives_help"), tokens));
    }
    if let Some(code) = dialog.error {
        content = content.push(fit::prose(error_text(code)).color(tokens.status.danger));
    }
    let check = layout::primary_icon_button(
        Icon::Test,
        t!("scan.start.check"),
        Some(wrap(ScanMsg::Start)),
    );
    let cancel = layout::secondary_icon_button(
        Icon::Close,
        t!("scan.start.cancel"),
        Some(wrap(ScanMsg::CancelStart)),
    );
    content
        .push(layout::button_row(Some(check), [cancel], []))
        .into()
}

/// The dialog as a card over the main window.
pub fn overlay<'a>(dialog: &'a StartDialog, tokens: &'static Tokens) -> Element<'a, Message> {
    Message::overlay(
        title(),
        body(dialog, tokens),
        layout::MEDIUM_DIALOG_WIDTH,
        tokens,
    )
}
