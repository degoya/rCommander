//! The form of a plugin's connection (RC-130-09), in a server's form's place: what the plugin's
//! manifest asks for, each line with its label, the approval of the address in words that name it,
//! and Delete, Open and Save in the card's one row of buttons. A stored value is never shown, only
//! that one is stored. The plugin's own texts are somebody else's: they carry no access key.

use iced::{
    Alignment, Element, Length,
    widget::{Column, column, row, text::Wrapping},
};
use rc_engine::{ConnectionField, ConnectionPluginInfo, ConnectionSlot, FolderId, FolderNode};
use rc_vault::SecretString;
use rcubes::input;

use super::{Actions, field, hint, label, wrap};
use crate::{
    app::{
        Message,
        connections::{
            ConnMsg, ConnectionManager,
            plugin_connection::{
                KIND_STOP, PLUGIN_NAME_FIELD, Part, PluginConnMsg, PluginForm, state_text,
            },
            tree_edit::{TreeAction, TreeMsg},
        },
        dialog_windows::{DialogWindow, form_report},
    },
    i18n::t,
    theme::{
        self, Tokens, fit, focus,
        form_area::form_area,
        icon::Icon,
        layout::{self, Labeled},
    },
};

/// The width of the labels in front of the controls, as in a server's form.
const LABEL_WIDTH: f32 = 150.0;
/// The width of the choices.
const CHOICE_WIDTH: f32 = 260.0;
/// The stops of the focus ring whose labels are no names of their own.
const FOLDER_STOP: &str = "rcommander.connections.plugin.folder";
const APPROVE_STOP: &str = "rcommander.connections.plugin.approve";

fn msg(message: PluginConnMsg) -> Message {
    wrap(ConnMsg::Plugin(message))
}

/// What a new connection is: a server, or one of an installed connection plugin; `None` without
/// such a plugin.
pub(super) fn kind_row<'a>(
    manager: &'a ConnectionManager,
    chosen: Option<&str>,
) -> Option<Element<'a, Message>> {
    let plugins = &manager.plugin_kinds.plugins;
    if plugins.is_empty() {
        return None;
    }
    let server = Labeled(None, t!("plugin_connection.server").to_owned());
    let options = plugins
        .iter()
        .map(|plugin| Labeled(Some(plugin.id.clone()), plugin.name.clone()));
    let choice = layout::choice(
        std::iter::once(server).chain(options).collect(),
        Some(&chosen.map(str::to_owned)),
        |plugin| msg(PluginConnMsg::Kind(plugin)),
        t!("plugin_connection.kind"),
        CHOICE_WIDTH,
    )
    .id(KIND_STOP);
    Some(line(t!("plugin_connection.kind"), choice))
}

/// One labelled line of the form.
fn line<'a>(
    title: impl iced::widget::text::IntoFragment<'a>,
    control: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    let title = label(title).wrapping(Wrapping::WordOrGlyph);
    layout::label_row(LABEL_WIDTH, title, control)
}

fn under<'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    layout::indented(LABEL_WIDTH, content)
}

pub(super) fn side<'a>(
    manager: &'a ConnectionManager,
    form: &'a PluginForm,
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    let title = if form.id.is_some() {
        t!("connections.edit_title")
    } else {
        t!("connections.new_title")
    };
    let mut side = column![label(title).font(theme::UI_FONT_STRONG)].spacing(10);
    if let Some(info) = form.id.and_then(|id| manager.tree.plugin(id)) {
        side = side.push(
            fit::prose(t!(
                "plugin_connection.state_line",
                plugin = info.plugin_name,
                state = state_text(info)
            ))
            .color(if info.ready {
                tokens.text_secondary
            } else {
                tokens.status.danger
            }),
        );
    }
    let mut rows = Column::new().spacing(8);
    if form.id.is_none()
        && let Some(kind) = kind_row(manager, Some(&form.plugin))
    {
        rows = rows.push(kind);
    }
    rows = match &form.asks {
        Some(asks) => fields(manager, form, asks, rows, tokens),
        // Without the plugin nobody knows what its fields are.
        None => rows
            .push(line(t!("connections.field.name"), label(&*form.name)))
            .push(line(
                t!("plugin_connection.address"),
                fit::prose(&*form.address),
            ))
            .push(fit::prose(t!("plugin_connection.no_plugin")).color(tokens.text_secondary)),
    };
    side.push(form_area(
        rows.padding([0, 12]),
        form_report(DialogWindow::Connections),
    ))
    .into()
}

fn fields<'a>(
    manager: &'a ConnectionManager,
    form: &'a PluginForm,
    asks: &'a ConnectionPluginInfo,
    mut rows: Column<'a, Message>,
    tokens: &'static Tokens,
) -> Column<'a, Message> {
    let mut lines: Vec<Element<'a, Message>> = Vec::new();
    let mut push = |part: &Part, control: Element<'a, Message>| {
        let mut one = column![control].spacing(2);
        if let Some(error) = form.error(part) {
            one = one.push(under(
                fit::prose(error).size(12).color(tokens.status.danger),
            ));
        }
        lines.push(one.into());
    };
    push(
        &Part::Name,
        line(
            t!("connections.field.name"),
            field(t!("connections.field.name"), "", &form.name)
                .id(PLUGIN_NAME_FIELD)
                .on_input(|name| msg(PluginConnMsg::Name(name)))
                .on_submit(wrap(ConnMsg::Save)),
        ),
    );
    push(&Part::Folder, folder_row(manager, form));
    if asks.address.entered {
        push(
            &Part::Address,
            line(
                t!("plugin_connection.address"),
                field(
                    t!("plugin_connection.address"),
                    t!("plugin_connection.address_hint"),
                    &form.address,
                )
                .on_input(|address| msg(PluginConnMsg::Address(address)))
                .on_submit(wrap(ConnMsg::Save)),
            ),
        );
    }
    for asked in &asks.fields {
        push(
            &Part::Field(asked.key.clone()),
            field_row(form, asked, tokens),
        );
    }
    for slot in &asks.slots {
        push(&Part::Slot(slot.name.clone()), slot_row(form, slot, tokens));
    }
    rows = rows.extend(lines);
    if !asks.slots.is_empty() {
        rows = rows.push(under(fit::help_line(
            t!("plugin_connection.secret_hint"),
            tokens,
        )));
    }
    if form.drops() {
        rows = rows.push(under(
            fit::prose(t!("plugin_connection.address_changed")).color(tokens.status.danger),
        ));
    }
    rows.push(under(approval(form)))
}

/// The folders of the tree as `outer / inner`, the root first.
fn folder_row<'a>(manager: &'a ConnectionManager, form: &'a PluginForm) -> Element<'a, Message> {
    fn gather(nodes: &[FolderNode], above: &str, found: &mut Vec<Labeled<Option<FolderId>>>) {
        for node in nodes {
            let path = format!("{above}{}", node.folder.name);
            found.push(Labeled(Some(node.folder.id), path.clone()));
            gather(&node.folders, &format!("{path} / "), found);
        }
    }
    let mut folders = vec![Labeled(None, t!("plugin_connection.root").to_owned())];
    gather(&manager.tree.tree.folders, "", &mut folders);
    let choice = layout::choice(
        folders,
        Some(&form.folder),
        |folder| msg(PluginConnMsg::Folder(folder)),
        t!("plugin_connection.folder"),
        CHOICE_WIDTH,
    )
    .id(FOLDER_STOP);
    line(t!("plugin_connection.folder"), choice)
}

/// A field of the manifest: a line of text, or one of its choices; its help under it.
fn field_row<'a>(
    form: &'a PluginForm,
    asked: &'a ConnectionField,
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    let value = form.fields.get(&asked.key);
    let edit = |value: String| msg(PluginConnMsg::Field(asked.key.clone(), value));
    let control: Element<'a, Message> = if asked.choices.is_empty() {
        // field-label: the plugin's label for it in the form's label column (`line`)
        field(&asked.label, "", value.map_or("", String::as_str))
            .on_input(edit)
            .on_submit(wrap(ConnMsg::Save))
            .into()
    } else {
        let choices = asked.choices.iter();
        layout::choice(
            choices
                .map(|one| Labeled(one.clone(), one.clone()))
                .collect(),
            value,
            edit,
            &format!("plugin field {}", asked.key),
            CHOICE_WIDTH,
        )
        .into()
    };
    let mut lines = column![line(&*asked.label, control)].spacing(2);
    if let Some(help) = &asked.help {
        lines = lines.push(under(fit::help_line(&**help, tokens)));
    }
    lines.into()
}

/// A secret slot: hidden, its placeholder saying whether a value is stored, and the button that
/// takes the stored one away.
fn slot_row<'a>(
    form: &'a PluginForm,
    slot: &'a ConnectionSlot,
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    let name = &slot.name;
    let keeps = form.keeps(name);
    let goes = form.has_stored(name) && !keeps;
    let placeholder = if keeps {
        t!("connections.secret_stored")
    } else if goes {
        t!("plugin_connection.secret_goes")
    } else {
        t!("plugin_connection.secret_none")
    };
    let typed = |value: String| {
        msg(PluginConnMsg::Typed(
            name.clone(),
            SecretString::from(value),
        ))
    };
    // field-label: the plugin's label for it in the form's label column (`line`)
    let input = field(&slot.label, placeholder, form.typed(name))
        .secret()
        .on_input(typed)
        .on_submit(wrap(ConnMsg::Save))
        .width(Length::Fill);
    let mut control = row![input].spacing(6).align_y(Alignment::Center);
    if form.has_stored(name) {
        let (icon, title) = if goes {
            (Icon::Undo, t!("plugin_connection.keep"))
        } else {
            (Icon::Delete, t!("plugin_connection.clear"))
        };
        control = control.push(layout::small_icon_button(
            Some(icon),
            title,
            Some(msg(PluginConnMsg::Clear(name.clone()))),
        ));
    }
    let mut lines = column![line(&*slot.label, control)].spacing(2);
    if slot.required && !keeps && form.typed(name).is_empty() {
        lines = lines.push(under(hint(t!("plugin_connection.secret_needed"), tokens)));
    }
    lines.into()
}

/// The person's approval, in words that name the address; off while there is none.
fn approval<'a>(form: &'a PluginForm) -> Element<'a, Message> {
    let address = form.address.trim();
    let title = if address.is_empty() {
        t!("plugin_connection.approve_none").to_owned()
    } else {
        t!(
            "plugin_connection.approve",
            address = theme::ellipsis::visible(address)
        )
    };
    let on = !address.is_empty();
    let toggled = on.then(|| msg(PluginConnMsg::Approve(!form.approved)));
    let check = input::checkbox(title, form.approved, toggled.clone())
        .look(theme::cubes::check())
        .width(Length::Fill);
    focus::Stop::toggle(check, APPROVE_STOP, toggled)
        .id(APPROVE_STOP)
        .into()
}

/// Delete, Open and Save, beside Close in the card's row of buttons. Open is for the connection as
/// stored, so not while the form has edits.
pub(super) fn actions<'a>(manager: &ConnectionManager, form: &PluginForm) -> Actions<'a> {
    let stored = form.id.filter(|_| !manager.busy);
    let ready = stored
        .filter(|_| !form.dirty)
        .filter(|id| manager.tree.plugin(*id).is_some_and(|info| info.ready));
    Actions {
        left: vec![layout::secondary_icon_button(
            Icon::Delete,
            t!("plugin_connection.delete"),
            stored.map(|_| wrap(ConnMsg::Tree(TreeMsg::Action(TreeAction::Delete)))),
        )],
        right: vec![
            layout::secondary_icon_button(
                Icon::Open,
                t!("connections.open_files"),
                ready.map(|id| msg(PluginConnMsg::Open(id))),
            ),
            layout::primary_icon_button(
                Icon::Save,
                t!("connections.save"),
                (form.can_save() && !manager.busy).then(|| wrap(ConnMsg::Save)),
            ),
        ],
    }
}
