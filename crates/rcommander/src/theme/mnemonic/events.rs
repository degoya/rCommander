//! What the scope asks of a key event before it passes it on (`scope.rs`).

use std::borrow::Cow;

use iced::{event::Event, keyboard};

use crate::keymap;

/// `event` with the key that is meant (`keymap::meant`): a control that asks for the name alone
/// would take the keypad's "," for `Delete`.
pub(super) fn meant(event: &Event) -> Cow<'_, Event> {
    let Event::Keyboard(
        keyboard::Event::KeyPressed {
            key: named,
            modified_key,
            modifiers,
            ..
        }
        | keyboard::Event::KeyReleased {
            key: named,
            modified_key,
            modifiers,
            ..
        },
    ) = event
    else {
        return Cow::Borrowed(event);
    };
    let meant = keymap::meant(named, modified_key, *modifiers);
    if meant == named {
        return Cow::Borrowed(event);
    }
    let mut event = event.clone();
    if let Event::Keyboard(
        keyboard::Event::KeyPressed { key, .. } | keyboard::Event::KeyReleased { key, .. },
    ) = &mut event
    {
        key.clone_from(meant);
    }
    Cow::Owned(event)
}

/// Whether `event` is a key press or an input method's text.
pub(super) fn typing(event: &Event) -> bool {
    matches!(
        event,
        Event::Keyboard(keyboard::Event::KeyPressed { .. }) | Event::InputMethod(_)
    )
}

/// Whether `event` is Enter or Space, which press a button.
pub(super) fn presses(event: &Event) -> bool {
    matches!(
        event,
        Event::Keyboard(keyboard::Event::KeyPressed {
            key: keyboard::Key::Named(keyboard::key::Named::Enter | keyboard::key::Named::Space),
            ..
        })
    )
}

/// `event` without the text it types.
pub(super) fn untyped(event: &Event) -> Event {
    match event {
        Event::Keyboard(keyboard::Event::KeyPressed {
            key,
            modified_key,
            physical_key,
            location,
            modifiers,
            repeat,
            ..
        }) => Event::Keyboard(keyboard::Event::KeyPressed {
            key: key.clone(),
            modified_key: modified_key.clone(),
            physical_key: *physical_key,
            location: *location,
            modifiers: *modifiers,
            text: None,
            repeat: *repeat,
        }),
        other => other.clone(),
    }
}
