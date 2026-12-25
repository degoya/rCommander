//! The new addresses that wait for the person (RC-130-84, `connections/held.rs`): a line with "Take
//! over" under the form of the connection, and the list of a source on the inventories page with
//! "Take over all" for the lines it shows.

use iced::{
    Alignment, Element, Length,
    widget::{Column, row},
};
use rc_engine::inventory::{HeldAddress, InventorySourceId, SeenAddress};

use super::{hint, label, wrap};
use crate::{
    app::{
        Message,
        connections::{
            ConnMsg, ConnectionManager,
            held::{moved_text, shown_address},
        },
    },
    i18n::t,
    theme::{self, Tokens, fit, layout},
};

/// The most addresses a source shows at once. "Take over all" takes these, no unseen one.
const SHOWN: usize = 50;

/// `text` with a button that takes over `held` beside it.
fn line<'a>(text: String, held: &HeldAddress) -> Element<'a, Message> {
    let take_over = wrap(ConnMsg::TakeOver(vec![SeenAddress::from(held)]));
    row![
        fit::prose(text).width(Length::Fill),
        layout::small_icon_button(None, t!("inventory.take_over"), Some(take_over)),
    ]
    .spacing(8)
    .align_y(Alignment::Center)
    .into()
}

/// Under the form of a connection: the address it has, the one its inventory names now.
pub(super) fn connection<'a>(held: &HeldAddress, tokens: &'static Tokens) -> Element<'a, Message> {
    let address = &held.address;
    let text = t!(
        "inventory.held_connection",
        from = shown_address(&address.host, address.port),
        to = shown_address(&address.new_host, address.new_port)
    );
    Column::new()
        .spacing(4)
        .push(line(text, held))
        .push(hint(t!("inventory.held_help"), tokens))
        .into()
}

/// On the inventories page: the addresses that wait for the connections of `source`; nothing
/// without one.
pub(super) fn source<'a>(
    manager: &'a ConnectionManager,
    source: InventorySourceId,
    tokens: &'static Tokens,
) -> Option<Element<'a, Message>> {
    let held = manager.held_of(source);
    if held.is_empty() {
        return None;
    }
    let shown = &held[..held.len().min(SHOWN)];
    let title = t!("inventory.held_title", count = held.len());
    let mut lines = Column::new()
        .spacing(4)
        .push(label(title).font(theme::UI_FONT_STRONG))
        .push(hint(t!("inventory.held_help"), tokens));
    for held in shown {
        lines = lines.push(line(moved_text(&held.address), held));
    }
    let more = held.len() - shown.len();
    if more > 0 {
        lines = lines.push(fit::prose(t!("inventory.held_more", count = more)));
    }
    if shown.len() > 1 {
        let all = shown.iter().map(|held| SeenAddress::from(*held)).collect();
        lines = lines.push(layout::small_icon_button(
            None,
            t!("inventory.take_over_all"),
            Some(wrap(ConnMsg::TakeOver(all))),
        ));
    }
    Some(lines.into())
}
