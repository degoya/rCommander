//! Drawing the manager on the window's dialog layer: the tree on the left (`view/tree.rs`), the
//! form or the master-password prompt on the right (`view/form.rs`), the note and the buttons
//! below in one row; an import page in place of both (`view/import.rs`, `view/tc_import.rs`,
//! `view/rdm_import.rs`), its options and buttons in the same row, the Total Commander one under its own title. The
//! manager is a large dialog: its card fills the window but for a margin, so a form scrolls only
//! in a window too small for it.

mod certificate;
mod form;
mod form_controls;
mod form_labels;
mod forwards;
mod held;
mod import;
mod inventory;
mod key_setup;
mod login_password;
mod menu;
mod plugin_connection;
mod rdm_import;
mod remote;
mod source_access;
mod sources;
mod tc_import;
mod toolbar;
mod tree;
mod vault_prompt;

use iced::{
    Alignment, Element, Length,
    widget::{Row, Space, column, container, row, text, text_input},
};

use super::{
    ConnMsg, ConnectionManager,
    vault::{AfterVault, Ask, VaultPrompt},
};
use crate::{
    app::Message,
    i18n::t,
    theme::{self, Tokens, icon::Icon, layout},
};

pub(super) use crate::theme::fit::{cell, cut, hint, label, path_cell, table_row};

/// The name field of a new or renamed node in the tree.
pub const NAME_FIELD: &str = "rcommander.connections.tree_name";
/// The tree's filter.
pub const FILTER_FIELD: &str = "rcommander.connections.filter";
/// The tree's scrolled list, kept on the cursor by the keyboard.
pub const TREE_SCROLL_ID: &str = "rcommander.connections.tree";
/// The tree as a stop of the focus ring (RC-080-16).
pub const TREE_STOP_ID: &str = "rcommander.connections.tree_stop";
/// The tree's side, which its context menu is placed in (RC-100-63).
pub const TREE_SIDE_ID: &str = "rcommander.connections.tree_side";
/// The master-password field.
pub const VAULT_FIELD: &str = "rcommander.connections.vault";

fn wrap(message: ConnMsg) -> Message {
    Message::Connections(message)
}

/// A page's share of the card's one row of buttons: options on the left, buttons beside Close.
#[derive(Default)]
struct Actions<'a> {
    left: Vec<Element<'a, Message>>,
    right: Vec<Element<'a, Message>>,
}

/// The manager over the window: a large dialog, or the small unlock prompt a connection asked
/// for on its own.
pub fn layer<'a>(manager: &'a ConnectionManager, tokens: &'static Tokens) -> Element<'a, Message> {
    if let Some(title) = prompt_title(manager)
        && let Some(fields) = prompt_body(manager, tokens)
    {
        let head = Message::dialog_head(label(title).font(theme::UI_FONT_STRONG));
        return layout::dialog_card(head, fields, layout::SMALL_DIALOG_WIDTH, tokens);
    }
    theme::large_dialog(
        Message::dialog_head(label(title(manager)).size(18)),
        body(manager, tokens),
        tokens,
    )
}

/// The unlock prompt a connection asked for alone, without its head: the content of its window
/// of its own (RC-080-23, `dialog_windows/questions.rs`); `None` while the manager shows more.
pub fn prompt_body<'a>(
    manager: &'a ConnectionManager,
    tokens: &'static Tokens,
) -> Option<Element<'a, Message>> {
    if !manager.prompt_only {
        return None;
    }
    if let Some(asked) = &manager.login_password {
        return Some(login_password::fields(asked, tokens));
    }
    let prompt = manager.prompt.as_ref()?;
    Some(form::vault_fields(prompt, tokens))
}

/// The title of the prompt a connection asked for alone, for its window's title bar.
pub fn prompt_title(manager: &ConnectionManager) -> Option<&'static str> {
    if !manager.prompt_only {
        return None;
    }
    if manager.login_password.is_some() {
        return Some(t!("connections.login_password.title"));
    }
    Some(prompt_words(manager.prompt.as_ref()?).0)
}

/// The manager's title: the settings open the Total Commander import, which takes more than
/// connections.
pub fn title(manager: &ConnectionManager) -> &'static str {
    if manager.tc_import.is_some() {
        t!("tc_import.title")
    } else {
        t!("connections.title")
    }
}

/// The manager's page and its one row of buttons: the card's content over the main window, the
/// whole of its own window (RC-080-15).
pub fn body<'a>(manager: &'a ConnectionManager, tokens: &'static Tokens) -> Element<'a, Message> {
    let (body, actions): (Element<'a, Message>, Actions<'a>) =
        match (&manager.tc_import, &manager.import, &manager.rdm_import) {
            // The inventories page (RC-100-39), unless the vault's prompt is asked over it.
            (None, None, None) if manager.prompt.is_none() && manager.inventory.is_some() => {
                let page = manager.inventory.as_ref().expect("checked in the guard");
                (
                    inventory::page(manager, page, tokens),
                    inventory::actions(page),
                )
            }
            // The page of the secret sources' addresses (RC-130-11), as the inventories'.
            (None, None, None) if manager.prompt.is_none() && manager.source_access.is_some() => {
                let page = manager.source_access.as_ref();
                let page = page.expect("checked in the guard");
                (
                    source_access::page(manager, page, tokens),
                    source_access::actions(page),
                )
            }
            (Some(dialog), _, _) => match &manager.prompt {
                Some(prompt) => (form::vault_prompt(prompt, tokens), Actions::default()),
                None => (tc_import::page(dialog, tokens), tc_import::actions(dialog)),
            },
            (None, Some(dialog), _) => match &manager.prompt {
                Some(prompt) => (form::vault_prompt(prompt, tokens), Actions::default()),
                None => (
                    import::page(manager, dialog, tokens),
                    import::actions(dialog),
                ),
            },
            (None, None, Some(dialog)) => (
                rdm_import::page(dialog, tokens),
                rdm_import::actions(dialog),
            ),
            (None, None, None) => (
                row![
                    // The tree and the form share the window's width, 2:3.
                    container(tree::side(manager, tokens))
                        .width(Length::FillPortion(2))
                        .height(Length::Fill),
                    container(form::side(manager, tokens))
                        .width(Length::FillPortion(3))
                        .height(Length::Fill),
                ]
                .spacing(16)
                .height(Length::Fill)
                .into(),
                form::actions(manager),
            ),
        };
    let note: Element<'a, Message> = match &manager.note {
        Some((note, error)) => {
            let color = if *error {
                tokens.status.danger
            } else {
                tokens.text_secondary
            };
            let note = label(note.as_str())
                .color(color)
                .wrapping(text::Wrapping::WordOrGlyph);
            // A running test turns a circle beside its note (RC-120-20).
            if manager.testing {
                row![theme::spinner::spinner(tokens.accent), note]
                    .spacing(8)
                    .align_y(Alignment::Center)
                    .into()
            } else {
                note.into()
            }
        }
        None => Space::new().into(),
    };
    // One row: the page's options, the note, the page's buttons and Close.
    let buttons = Row::with_children(actions.left)
        .push(container(note).width(Length::Fill))
        .extend(actions.right)
        .push(layout::secondary_icon_button(
            Icon::Close,
            t!("connections.close"),
            Some(wrap(ConnMsg::Close)),
        ))
        .spacing(12)
        .align_y(Alignment::Center);
    column![body, buttons].spacing(12).into()
}

/// The prompt's title and explanation.
pub(super) fn prompt_words(prompt: &VaultPrompt) -> (&'static str, &'static str) {
    match (prompt.ask, &prompt.after) {
        (Ask::Unlock, AfterVault::Nothing | AfterVault::Retry(_)) => (
            t!("connections.vault.unlock_title"),
            t!("connections.vault.needed_help"),
        ),
        (Ask::Create, _) => (
            t!("connections.vault.create_title"),
            t!("connections.vault.create_help"),
        ),
        (Ask::Unlock, _) => (
            t!("connections.vault.unlock_title"),
            t!("connections.vault.unlock_help"),
        ),
    }
}

/// A one-line text field of the dialog's look; `placeholder` is an example or a hint, its label
/// stands beside or over it (RC-110-78).
pub(super) fn field<'a>(placeholder: &str, value: &str) -> text_input::TextInput<'a, Message> {
    // field-label: each call names its field
    text_input(placeholder, value)
        .style(theme::text_field)
        .font(theme::UI_FONT)
        .size(theme::TEXT_SIZE)
        .padding([5, 8])
}
