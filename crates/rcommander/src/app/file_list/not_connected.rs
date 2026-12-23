//! A panel whose tab came back at the start and is not connected yet (RC-130-14): instead of the
//! list one quiet line that says so and how to go on. Enter, Ctrl+R or a click opens the tab as
//! selecting it does; nothing else does, so the window contacts no server by itself.

use iced::{
    Alignment, Element, Length,
    widget::{column, container, mouse_area},
};
use rc_engine::{Command, PanelId, SelectTabRequest};

use crate::{
    app::{App, Effect, Message},
    i18n::t,
    theme::{Tokens, fit},
};

/// What stands in the place of `side`'s list.
pub(super) fn notice(side: PanelId, tokens: &'static Tokens) -> Element<'static, Message> {
    let text = column![
        fit::label(t!("panel.not_connected")),
        fit::hint(t!("panel.not_connected_hint"), tokens),
    ]
    .spacing(4)
    .align_x(Alignment::Center);
    let area = container(text).padding(12).center(Length::Fill).clip(true);
    // focus-ring: pointer only (the panel's Enter does the same)
    mouse_area(area).on_press(Message::Open(side, 0)).into()
}

impl App {
    /// A click on `panel` while it is not connected: the panel becomes active and opens its tab.
    /// `None` for every other panel.
    pub(in crate::app) fn connect(&self, panel: PanelId) -> Option<Effect> {
        if !self.pane(panel).state.unconnected {
            return None;
        }
        let shown = self.tabs.strips[panel.index()]
            .iter()
            .find(|tab| tab.active)?;
        let mut commands = Vec::with_capacity(2);
        if panel != self.active {
            commands.push(Command::SwitchActivePanel { panel: Some(panel) });
        }
        commands.push(Command::SelectTab(SelectTabRequest {
            panel: Some(panel),
            tab: shown.id,
        }));
        Some(Effect::Dispatch(panel, commands))
    }

    /// Enter and Ctrl+R in the active panel while it is not connected: its tab is opened.
    pub(in crate::app) fn connect_instead(&self, command: &Command) -> Option<Effect> {
        let opens = matches!(
            command,
            Command::OpenEntry { .. }
                | Command::OpenFile { path: None, .. }
                | Command::Refresh { .. }
        );
        opens.then(|| self.connect(self.active)).flatten()
    }
}

#[cfg(test)]
#[path = "not_connected_tests.rs"]
mod tests;
