//! Drawing a drive's context menu and the network drive dialogs (RC-010-16).
//!
//! The context menu is a card titled with the drive: under the drive's button when a right click
//! on the bar opened it, else where the drive menu it replaces stood (`place.rs`, RC-100-62); a
//! click beside it closes it. A dialog is a small card over the dimmed
//! window that takes every click (`theme::layout`), or a window of its own (RC-080-23,
//! `dialog_windows.rs`).

use std::iter;

use iced::{
    Alignment, Element, Length, Size,
    mouse::Interaction,
    widget::{button, column, container, mouse_area, responsive, row, stack},
};
use rcubes::{
    float::{self, Select},
    focus::Marked,
    input,
};

use super::{
    DriveMessage,
    actions::{DriveAction, DriveContext},
    network::{MapForm, NetworkDialog, NetworkForm, NetworkMsg, Phase, REMOTE_FIELD, UnmapForm},
    place::{self, Anchor},
    view::display_name,
};
use crate::{
    app::{App, Message, dialog_windows::DialogWindow, popup},
    i18n::t,
    theme::{
        self, Tokens, cubes,
        fit::{self, line, prose},
        focus,
        icon::Icon,
        layout, settle,
    },
};

const CONTEXT_WIDTH: f32 = 300.0;
const LABEL_WIDTH: f32 = 120.0;
/// The name column of the disconnect dialog: a letter, or a volume's name on macOS.
const LETTER_WIDTH: f32 = 40.0;
const VOLUME_WIDTH: f32 = 120.0;

/// `base` with the open context menu or dialog over it.
pub(super) fn with_network<'a>(
    app: &'a App,
    base: Element<'a, Message>,
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    // In a window of its own (RC-080-23), the dialog draws there.
    let dialog = app.drive_bar.dialog.as_ref();
    if let Some(dialog) = dialog.filter(|_| !app.windowed(DialogWindow::Network)) {
        let card = body(dialog, tokens);
        let layer = Message::overlay(title(dialog), card, layout::SMALL_DIALOG_WIDTH, tokens);
        return stack![base, layer].into();
    }
    match app
        .drive_bar
        .context
        .as_ref()
        .and_then(|context| context_layer(app, context, tokens))
    {
        Some(layer) => stack![base, layer].into(),
        None => base,
    }
}

/// The dialog's title: in its card's head, or in its window's title bar.
pub fn title(dialog: &NetworkDialog) -> &'static str {
    match dialog.form {
        NetworkForm::Map(_) => t!("network.map_title"),
        NetworkForm::Unmap(_) => t!("network.unmap_title"),
    }
}

/// The dialog's fields and buttons: on its card, or filling a window of its own.
pub fn body<'a>(dialog: &'a NetworkDialog, tokens: &'static Tokens) -> Element<'a, Message> {
    match &dialog.form {
        NetworkForm::Map(form) => map_card(form, tokens),
        NetworkForm::Unmap(form) => unmap_card(form, tokens),
    }
}

/// The sign of an action in the menus.
pub(super) fn action_symbol(action: DriveAction) -> char {
    match action {
        DriveAction::MapNetwork => '\u{2795}',
        DriveAction::UnmapNetwork => '\u{2716}',
    }
}

/// The context menu where its anchor says, headed by the drive's name; nothing while its button is
/// measured.
fn context_layer<'a>(
    app: &'a App,
    context: &'a DriveContext,
    tokens: &'static Tokens,
) -> Option<Element<'a, Message>> {
    let anchor = app.drive_bar.anchor;
    if anchor == Anchor::Measuring {
        return None;
    }
    let drives = &app.drive_bar.drives;
    let name = drives
        .iter()
        .find(|drive| drive.id == context.drive)
        .map_or_else(|| context.drive.clone(), display_name);
    let actions = context.actions.iter().map(|action| {
        let run = DriveMessage::Run(context.panel, *action, Some(context.drive.clone()));
        popup::entry(action.label(), Some(Message::Drive(run)))
            .icon(cubes::sign(action_symbol(*action)))
            .into()
    });
    let items: Vec<_> = iter::once(float::Item::Heading(name))
        .chain(actions)
        .collect();
    let size = Size::new(
        CONTEXT_WIDTH,
        place::card_height(items.len(), f32::INFINITY),
    );
    let menu = move |area| {
        let at = match anchor {
            Anchor::Under(button) => place::place(button, size, area).position(),
            _ => place::fixed_at(context.panel, area),
        };
        popup::placed(
            t!("keys.panel.context_menu"),
            at,
            cubes::drive_menu(tokens).width(CONTEXT_WIDTH, CONTEXT_WIDTH),
            items.clone(),
            Message::Drive(DriveMessage::CloseMenu),
        )
    };
    Some(responsive(menu).into())
}

fn map_card<'a>(form: &'a MapForm, tokens: &'static Tokens) -> Element<'a, Message> {
    let editing = form.phase != Phase::Running;
    let hint = if form.mount_points {
        t!("network.share_hint")
    } else {
        t!("network.folder_hint")
    };
    let folder = t!("network.folder");
    let mut remote = input::field(Marked::parse(folder), &form.remote)
        .placeholder(hint)
        .look(theme::cubes::field().padding([4, 8]))
        .id(REMOTE_FIELD);
    if editing {
        remote = remote.on_input(|typed| network(NetworkMsg::Remote(typed)));
    }
    let remote = layout::keyed(focus::Stop::field(remote, folder), folder);
    if form.mount_points {
        return mount_card(form, remote, editing, tokens);
    }
    let letter: Element<'a, Message> = if form.letters.is_empty() {
        prose(t!("network.no_letter"))
            .color(tokens.text_secondary)
            .into()
    } else {
        let choose = |letter| network(NetworkMsg::Letter(letter));
        let drive = t!("network.letter");
        let list = Select::new(
            Marked::parse(drive),
            form.letters.as_slice(),
            form.letter,
            choose,
        )
        .look(cubes::choice())
        .width(90);
        layout::keyed(
            focus::Stop::pick(
                list,
                drive,
                focus::moves(&form.letters, form.letter.as_ref(), &choose),
            ),
            drive,
        )
    };
    let reconnect = layout::check(t!("network.reconnect"), form.reconnect, editing, |on| {
        network(NetworkMsg::Reconnect(on))
    });
    let mut body = column![
        labelled(folder, remote, tokens),
        labelled(t!("network.letter"), letter, tokens),
        reconnect,
        prose(t!("network.map_note")).color(tokens.text_secondary),
    ]
    .spacing(8);
    body = push_phase(body, &form.phase, t!("network.waiting"), tokens);
    let connect = (editing && form.ready()).then_some(NetworkMsg::Confirm);
    body.push(buttons(Icon::Connect, t!("network.connect"), connect))
        .into()
}

/// The map dialog where the system chooses the mount point (macOS, RC-110-40): the share, and
/// where it will appear instead of a letter and the reconnect choice.
fn mount_card<'a>(
    form: &'a MapForm,
    remote: Element<'a, Message>,
    editing: bool,
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    let mut body = column![
        labelled(t!("network.folder"), remote, tokens),
        prose(t!("network.mount_note")).color(tokens.text_secondary),
    ]
    .spacing(8);
    body = push_phase(body, &form.phase, t!("network.waiting_mount"), tokens);
    let connect = editing.then_some(NetworkMsg::Confirm);
    body.push(buttons(Icon::Connect, t!("network.connect"), connect))
        .into()
}

fn unmap_card<'a>(form: &'a UnmapForm, tokens: &'static Tokens) -> Element<'a, Message> {
    let editing = form.phase != Phase::Running;
    let mut body = column![].spacing(8);
    if form.drives.is_empty() {
        body = body.push(prose(t!("network.none")).color(tokens.text_secondary));
        return body
            .push(buttons(Icon::Disconnect, t!("network.disconnect"), None))
            .into();
    }
    let name_width = if form.mount_points {
        VOLUME_WIDTH
    } else {
        LETTER_WIDTH
    };
    let rows = form.drives.iter().enumerate().map(|(index, drive)| {
        let face = container(
            row![
                line(drive.label.as_str()).width(name_width),
                fit::path_line(drive.remote.as_str(), tokens.text, tokens)
            ]
            .spacing(8)
            .padding([0, 8])
            .align_y(Alignment::Center),
        )
        .height(theme::ROW_HEIGHT)
        .width(Length::Fill)
        .align_y(Alignment::Center)
        .style(move |_| theme::row(tokens, index == form.cursor, true, false));
        // focus-ring: pointer only (a row of the drives choice stop)
        mouse_area(face)
            .on_press(network(NetworkMsg::Choose(index)))
            .interaction(Interaction::Pointer)
            .into()
    });
    // The drives are one stop of the ring; the dialog moves the choice with the arrows.
    body = body.push(focus::choice(column(rows), "network.drives", None, None));
    let (question, confirm) = match form.chosen_label() {
        Some(drive) if form.in_use => (
            t!("network.in_use", drive = drive),
            t!("network.disconnect_anyway"),
        ),
        _ if form.mount_points => (
            t!("network.unmount_text").to_owned(),
            t!("network.disconnect"),
        ),
        _ => (
            t!("network.unmap_text").to_owned(),
            t!("network.disconnect"),
        ),
    };
    let question = prose(question);
    body = body.push(if form.in_use {
        question.color(tokens.status.danger)
    } else {
        question
    });
    body = push_phase(body, &form.phase, t!("network.disconnecting"), tokens);
    if form.in_use {
        let buttons = in_use_buttons(form, confirm);
        return settle::question(("in use", form.chosen()), body.push(buttons));
    }
    body.push(buttons(
        Icon::Disconnect,
        confirm,
        editing.then_some(NetworkMsg::Confirm),
    ))
    .into()
}

/// Cancel, the primary, which Enter takes, and "Disconnect anyway" for the drive asked about.
fn in_use_buttons<'a>(form: &UnmapForm, anyway: &'static str) -> Element<'a, Message> {
    let editing = form.phase != Phase::Running;
    let force = form.chosen().filter(|_| editing);
    layout::button_row(
        Some(layout::safe_button(
            Icon::Close,
            t!("network.cancel"),
            button::primary,
            Some(network(NetworkMsg::Close)),
        )),
        [layout::secondary_icon_button(
            Icon::Disconnect,
            anyway,
            force.map(|drive| network(NetworkMsg::Force(drive.to_owned()))),
        )],
        [],
    )
}

/// What the dialog is waiting for, or why the last try failed.
fn push_phase<'a>(
    body: iced::widget::Column<'a, Message>,
    phase: &'a Phase,
    waiting: &'static str,
    tokens: &'static Tokens,
) -> iced::widget::Column<'a, Message> {
    match phase {
        Phase::Editing => body,
        Phase::Running => body.push(prose(waiting).color(tokens.text_secondary)),
        Phase::Failed(error) => body.push(prose(error.as_str()).color(tokens.status.danger)),
    }
}

/// The confirming button with `icon` (the primary, disabled without `message`) and Cancel, on the right.
fn buttons<'a>(
    icon: Icon,
    confirm: &'static str,
    message: Option<NetworkMsg>,
) -> Element<'a, Message> {
    layout::button_row(
        Some(layout::primary_icon_button(
            icon,
            confirm,
            message.map(network),
        )),
        [layout::secondary_icon_button(
            Icon::Close,
            t!("network.cancel"),
            Some(network(NetworkMsg::Close)),
        )],
        [],
    )
}

fn labelled<'a>(
    label: &'static str,
    control: Element<'a, Message>,
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    layout::label_row(
        LABEL_WIDTH,
        layout::caption(label, Some(tokens.text_secondary)),
        control,
    )
}

fn network(message: NetworkMsg) -> Message {
    Message::Drive(DriveMessage::Network(message))
}
