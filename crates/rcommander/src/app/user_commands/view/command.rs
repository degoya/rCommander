//! The command's fields both forms share (RC-100-86): what it is - a program, internal rows or
//! another own command -, the command, and for a program its parameters, start folder, window and
//! "Run as administrator" (`*` in Total Commander), each with a line of help; and the building
//! blocks of both forms - the internal associations' window (RC-100-91) shares them. Each control
//! is a stop of the focus ring.

use std::borrow::Cow;

use iced::{
    Alignment, Element, Length,
    widget::{Column, container, row},
};
use rc_engine::{CommandKind, CommandRef, Show};
use rcubes::input;

use super::wrap;
use crate::{
    app::{
        Message,
        user_commands::{UcMsg, form::CmdMsg},
    },
    i18n::t,
    theme::{self, Tokens, fit, icon::Icon, layout},
};

/// The width of the labels in front of the controls.
const LABEL_WIDTH: f32 = 140.0;

/// A value and its text in a list.
pub(in crate::app) use crate::theme::layout::Labeled;

/// A one-line text field of the dialog's look, named `label` as the text beside it (`labeled`,
/// RC-110-78); `placeholder` is an example or a hint.
pub(in crate::app) fn field<'a>(
    label: &str,
    placeholder: &'a str,
    value: impl Into<Cow<'a, str>>,
) -> input::Field<'a, Message> {
    // field-label: each call names its field
    input::field(label, value)
        .placeholder(placeholder)
        .look(theme::cubes::field())
}

/// `control` behind its label.
pub(in crate::app) fn labeled<'a>(
    label: &'static str,
    control: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    layout::label_row(
        LABEL_WIDTH,
        fit::label(label),
        container(control).width(Length::Fill),
    )
}

/// A line of help under a control, in from the labels.
pub(in crate::app) fn help<'a>(
    words: &'static str,
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    indented(fit::help_line(words, tokens))
}

/// `control` under the controls, in from the labels: a checkbox that carries its own label, a
/// button for the field above.
pub(in crate::app) fn indented<'a>(
    control: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    layout::indented(LABEL_WIDTH, control)
}

/// A choice among `options` with `current` chosen, a stop of the ring named `label`: the arrows
/// choose the option before and after, as a closed combo box does.
pub(in crate::app) fn choice<'a, T>(
    options: Vec<Labeled<T>>,
    current: &T,
    on_select: impl Fn(T) -> Message + 'a,
    label: &str,
) -> Element<'a, Message>
where
    T: Clone + PartialEq + 'a,
{
    layout::choice(options, Some(current), on_select, label, 260).into()
}

/// A small button with its icon, a stop of the focus ring with the access key its title marks;
/// `None` draws it disabled.
pub(super) fn small<'a>(
    icon: Option<Icon>,
    title: &'static str,
    message: Option<UcMsg>,
) -> Element<'a, Message> {
    layout::small_icon_button(icon, title, message.map(wrap))
}

/// The key of what the form shows and "Add key..." (`key` its key as the palette prints it);
/// nothing for a new one, whose name the key would take before it is stored.
pub(super) fn key_row<'a>(stored: bool, key: Option<String>) -> Option<Element<'a, Message>> {
    if !stored {
        return None;
    }
    let shown = key.unwrap_or_else(|| t!("user_commands.key_none").to_owned());
    let line = row![
        fit::label(shown).width(Length::Fill),
        layout::secondary_icon_button(
            Icon::Shortcut,
            t!("user_commands.add_key"),
            Some(wrap(UcMsg::AddKey))
        ),
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    Some(labeled(t!("user_commands.field.key"), line))
}

/// The command's fields over `action`, each change through `to`: the kind, the command - with
/// what it holds for the kind -, and for a program its parameters, folder, window and elevation.
pub(in crate::app) fn fields<'a>(
    action: &CommandRef,
    to: fn(CmdMsg) -> Message,
    tokens: &'static Tokens,
) -> Column<'a, Message> {
    let kinds = vec![
        Labeled(
            CommandKind::Program,
            t!("user_commands.kind.program").to_owned(),
        ),
        Labeled(
            CommandKind::Internal,
            t!("user_commands.kind.internal").to_owned(),
        ),
        Labeled(CommandKind::Own, t!("user_commands.kind.own").to_owned()),
    ];
    let kind = choice(
        kinds,
        &action.kind,
        move |kind| to(CmdMsg::Kind(kind)),
        "user_commands.kind",
    );
    let command = field(
        t!("user_commands.field.command"),
        "",
        action.command.clone(),
    )
    .on_input(move |typed| to(CmdMsg::Command(typed)));
    let command_help = match action.kind {
        CommandKind::Program => t!("user_commands.help.program"),
        CommandKind::Internal => t!("user_commands.help.internal"),
        CommandKind::Own => t!("user_commands.help.own"),
    };
    let mut column = Column::new()
        .spacing(8)
        .push(labeled(t!("user_commands.field.kind"), kind))
        .push(labeled(t!("user_commands.field.command"), command))
        .push(help(command_help, tokens));
    if action.kind != CommandKind::Program {
        return column;
    }
    let params = field(t!("user_commands.field.params"), "", action.params.clone())
        .on_input(move |typed| to(CmdMsg::Params(typed)));
    let folder = field(
        t!("user_commands.field.folder"),
        t!("user_commands.folder_placeholder"),
        action.folder.clone(),
    )
    .on_input(move |typed| to(CmdMsg::Folder(typed)));
    let shows = vec![
        Labeled(Show::Normal, t!("user_commands.show.normal").to_owned()),
        Labeled(
            Show::Minimized,
            t!("user_commands.show.minimized").to_owned(),
        ),
        Labeled(
            Show::Maximized,
            t!("user_commands.show.maximized").to_owned(),
        ),
    ];
    let show = choice(
        shows,
        &action.show,
        move |show| to(CmdMsg::Show(show)),
        "user_commands.show",
    );
    let label = t!("user_commands.elevated");
    let elevated = layout::check(label, action.elevated, true, move |on| {
        to(CmdMsg::Elevated(on))
    });
    column = column
        .push(labeled(t!("user_commands.field.params"), params))
        .push(help(t!("user_commands.help.params"), tokens))
        .push(labeled(t!("user_commands.field.folder"), folder))
        .push(labeled(t!("user_commands.field.show"), show))
        .push(indented(elevated));
    if cfg!(not(windows)) {
        column = column.push(help(t!("user_commands.help.elevated_windows_only"), tokens));
    }
    column
}
