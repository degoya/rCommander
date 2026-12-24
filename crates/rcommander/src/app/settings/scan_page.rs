//! The settings' Virus check tab (RC-130-64): below the switch and its rows, what the scanner does
//! with a file's content, where its trial stands and "Test scanner". The trial runs only by that
//! button, never by itself.

use iced::Element;

use super::view::hint;
use crate::{
    app::{Message, scan},
    i18n::t,
    theme::Tokens,
};

/// The block below the rows; none while the check is off, `drafted` being the switch as the open
/// dialog has it: then the tab shows the switch alone.
pub(super) fn block<'a>(
    drafted: bool,
    tokens: &'static Tokens,
) -> impl Iterator<Item = Element<'a, Message>> {
    let shown = drafted || scan::known::on();
    let parts = shown.then(|| {
        [
            hint(t!("settings.scan.privacy"), tokens).into(),
            scan::view::trial_row(&scan::known::trial(), tokens),
        ]
    });
    parts.into_iter().flatten()
}
