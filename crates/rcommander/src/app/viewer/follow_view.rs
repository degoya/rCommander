//! What the viewer shows of following a file (`follow.rs`, RC-130-86): the switch in the title
//! row, and the word in the status line while the file or its server is away.

use iced::{
    Alignment, Element, Length,
    widget::{container, row},
};
use rcubes::input;

use super::{ViewerMessage, follow::State, keys::ListerKey, lister::Lister, wrap};
use crate::{
    app::Message,
    i18n::t,
    theme::{self, focus},
};

/// The `title` row with the switch at its end, where the file can be followed.
pub fn beside<'a>(lister: &Lister, title: Element<'a, Message>) -> Element<'a, Message> {
    if !lister.follow_offered() {
        return title;
    }
    let label = t!("viewer.follow");
    let pressed = wrap(ViewerMessage::Key(lister.id, ListerKey::Follow));
    let switch = input::checkbox(label, lister.follow.is_on(), Some(pressed.clone()))
        .look(theme::cubes::window_check().text(theme::TEXT_SIZE));
    row![
        container(title).width(Length::Fill).clip(true),
        focus::toggle(switch, label, Some(pressed)),
    ]
    .spacing(12)
    .align_y(Alignment::Center)
    .into()
}

/// Why nothing new comes, while the file is away.
pub fn trouble(lister: &Lister) -> Option<&'static str> {
    match lister.follow.on.as_ref()?.state {
        State::Live => None,
        State::Missing => Some(t!("viewer.follow_missing")),
        State::Lost => Some(t!("viewer.follow_lost")),
    }
}
