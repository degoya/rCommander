//! A function key that did nothing leaves a line in the error log with its reason (RC-130-110). A
//! menu, a question or a modal dialog takes the keys of the main window while it is open; when a
//! person sees none of them and the keys seem dead, the log says who had them.

use rc_engine::{Chord, Engine, Keymap};

use super::{App, Effect, Message, dialog_windows::DialogWindow};
use crate::i18n::t;

/// Who takes the main window's function keys.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Holder {
    /// A menu over the main window.
    Menu(&'static str),
    /// A modal dialog, and whether its window is on the screen.
    Dialog(DialogWindow, bool),
}

impl App {
    /// Who has the keys, when `message` is a function key pressed in the main window; `None` while
    /// nobody has, and for F10, which closes what is open.
    pub(super) fn key_holder(&self, message: &Message) -> Option<Holder> {
        let Message::Key(chord) = message else {
            return None;
        };
        if !function_key(chord) || !self.dialog_windows.main_has_focus() {
            return None;
        }
        let modal = self.wanted_windows().into_iter().find(|kind| kind.modal());
        if let Some(kind) = modal {
            let shown = self.dialog_windows.visible(kind).is_some();
            return Some(Holder::Dialog(kind, shown));
        }
        [
            (self.drive_bar.menu.is_some(), "drive menu"),
            (self.context_menu.is_some(), "context menu"),
            (self.dialog_windows.menu_bar.open.is_open(), "menu bar"),
            (self.tabs.popup.is_some(), "tabs menu"),
            (self.button_bar.menu.is_some(), "button bar menu"),
        ]
        .into_iter()
        .find_map(|(open, name)| open.then_some(Holder::Menu(name)))
    }
}

/// The line for the key that `holder` took without any effect.
pub(super) fn log(holder: Option<Holder>, effects: &[Effect]) {
    if let Some(holder) = holder.filter(|_| effects.is_empty()) {
        tracing::warn!(
            ?holder,
            "a function key ran nothing: something open has the keys"
        );
    }
}

/// The keymap in force, and beside `notice` the word that the person's own keys could not be read
/// and the standard ones are in force.
pub(super) async fn keymap(engine: &Engine, notice: Option<String>) -> (Keymap, Option<String>) {
    let unread = engine.keymap_unread().await;
    let notice = notice.or_else(|| unread.then(|| t!("status.keymap_unread").to_owned()));
    (engine.keymap().await, notice)
}

fn function_key(chord: &Chord) -> bool {
    let number = chord
        .key
        .strip_prefix('F')
        .and_then(|n| n.parse::<u8>().ok());
    number.is_some_and(|number| number != 10)
}

#[cfg(test)]
#[path = "unheard_tests.rs"]
mod tests;
