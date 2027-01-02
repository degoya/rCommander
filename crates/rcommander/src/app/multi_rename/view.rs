//! Drawing the multi-rename dialog over the dimmed window: Total Commander's layout - masks and
//! their placeholder buttons, search and replace, case and counter, the presets and the log on
//! top, the table `old name -> new name` with its conflicts below, the buttons at the bottom.

use iced::{
    Alignment, Color, Element, Length,
    widget::{Row, Space, column, container, row},
};
use rc_engine::MaskField;
use rcubes::float::Select;

use super::{
    CaseChoice, Field, Flag, MrMsg, MultiRenameDialog, Placeholder, PresetChoice, Preview, Status,
    controls::{field, field_sized, flag, indented, labelled, mask_field, small_button, wrap},
    fields,
    names::more_row,
    table::table,
};
use crate::{
    app::{
        Message,
        browse::{self, PathField},
    },
    i18n::{counted::Counted, t},
    theme::{
        self, Tokens,
        fit::{self, line},
        focus,
        icon::Icon,
        layout,
    },
};

const NUMBER_WIDTH: f32 = 70.0;

/// The dialog over the window.
pub fn overlay<'a>(dialog: &'a MultiRenameDialog, tokens: &'static Tokens) -> Element<'a, Message> {
    // A large dialog: the table takes the height the controls leave.
    let head = Message::titled_head(t!("multi_rename.title"));
    theme::large_dialog(head, body(dialog, tokens), tokens)
}

/// The controls, the table and the buttons: the card's content over the window, the whole of
/// its own window (RC-080-15).
pub fn body<'a>(dialog: &'a MultiRenameDialog, tokens: &'static Tokens) -> Element<'a, Message> {
    let danger = tokens.status.danger;
    column![
        masks(dialog, danger),
        placeholders(dialog),
        more_row(dialog),
        search(dialog),
        case_and_counter(dialog),
        presets(dialog),
        log(dialog),
        status(dialog, tokens, danger),
        table(dialog, tokens, danger),
        buttons(dialog),
    ]
    .spacing(8)
    .into()
}

/// The two masks, each with the position of its error underneath; locked while a name list
/// stands in for them.
fn masks(dialog: &MultiRenameDialog, danger: Color) -> Element<'_, Message> {
    let form = &dialog.form;
    let locked = form.names.is_some();
    let error = |mask: MaskField| match &dialog.preview {
        Preview::Failed(error) => error.mask.and_then(|(field, position)| {
            (field == mask).then(|| {
                t!(
                    "multi_rename.mask_error",
                    position = position,
                    error = error.text
                )
            })
        }),
        _ => None,
    };
    // field-label: the masks' captions before them (`multi_rename.name_mask`, `extension_mask`)
    let mut name = column![mask_field(
        t!("multi_rename.name_mask"),
        &form.name_mask,
        Field::NameMask,
        "[N]",
        locked
    )]
    .spacing(2);
    if let Some(error) = error(MaskField::Name) {
        name = name.push(fit::prose(error).color(danger));
    }
    // field-label: its caption before it (`multi_rename.extension_mask`)
    let mut extension = column![mask_field(
        t!("multi_rename.extension_mask"),
        &form.extension_mask,
        Field::ExtensionMask,
        "[E]",
        locked
    )]
    .spacing(2);
    if let Some(error) = error(MaskField::Extension) {
        extension = extension.push(fit::prose(error).color(danger));
    }
    row![
        labelled(t!("multi_rename.name_mask"), name),
        line(t!("multi_rename.extension_mask")),
        container(extension).width(220),
    ]
    .spacing(8)
    .align_y(Alignment::Start)
    .into()
}

/// The buttons `[N]`, `[N#-#]`, `[C]`, `[YMD]`, `[hms]` and the menu with all the others; each
/// goes into the mask typed in last; after it the content plugins' fields, if there are any. The
/// buttons are off while a name list is `locked` in.
fn placeholders(dialog: &MultiRenameDialog) -> Element<'_, Message> {
    let locked = dialog.form.names.is_some();
    let mut buttons = Row::new().spacing(6).align_y(Alignment::Center);
    for placeholder in Placeholder::BUTTONS {
        // A placeholder is the mask's own text: its button shows that text alone.
        buttons = buttons.push(small_button(
            None,
            placeholder.label(),
            (!locked).then_some(MrMsg::Insert(placeholder)),
        ));
    }
    let insert = |placeholder| wrap(MrMsg::Insert(placeholder));
    let more = Select::new(
        t!("multi_rename.more_placeholders"),
        Placeholder::MORE,
        None::<Placeholder>,
        insert,
    )
    .look(theme::cubes::choice())
    .placeholder(t!("multi_rename.more_placeholders"))
    .width(260);
    let more = focus::pick(
        more,
        t!("multi_rename.more_placeholders"),
        &Placeholder::MORE,
        None,
        insert,
    );
    // Wraps where a narrow window has no room for both lists.
    indented(
        buttons
            .push(more)
            .push(fields::picker(&dialog.fields))
            .wrap(),
    )
}

fn search(dialog: &MultiRenameDialog) -> Element<'_, Message> {
    let form = &dialog.form;
    column![
        labelled(
            t!("multi_rename.find"),
            row![
                field(
                    t!("multi_rename.find"),
                    &form.find,
                    Field::Find,
                    t!("multi_rename.find_hint")
                ),
                line(t!("multi_rename.replace")),
                field(
                    t!("multi_rename.replace"),
                    &form.replace,
                    Field::Replace,
                    ""
                ),
            ]
            .spacing(8)
            .align_y(Alignment::Center)
        ),
        indented(
            row![
                flag(
                    t!("multi_rename.case_sensitive"),
                    form.case_sensitive,
                    Flag::CaseSensitive
                ),
                flag(
                    t!("multi_rename.first_only"),
                    form.first_only,
                    Flag::FirstOnly
                ),
                flag(
                    t!("multi_rename.with_extension"),
                    form.with_extension,
                    Flag::WithExtension
                ),
                flag(t!("multi_rename.regex"), form.regex, Flag::RegEx),
                flag(
                    t!("multi_rename.substitute"),
                    form.substitute,
                    Flag::Substitute
                ),
            ]
            .spacing(16)
            .wrap()
            .vertical_spacing(6)
        ),
    ]
    .spacing(6)
    .into()
}

fn case_and_counter(dialog: &MultiRenameDialog) -> Element<'_, Message> {
    let form = &dialog.form;
    let invalid = match dialog.preview {
        Preview::Invalid(field) => Some(field),
        _ => None,
    };
    labelled(
        t!("multi_rename.case"),
        row![
            focus::pick(
                Select::new(
                    t!("multi_rename.case"),
                    CaseChoice::ALL,
                    Some(form.case),
                    |case| wrap(MrMsg::Case(case))
                )
                .look(theme::cubes::choice())
                .width(260),
                t!("multi_rename.case"),
                &CaseChoice::ALL,
                Some(&form.case),
                |case| wrap(MrMsg::Case(case)),
            ),
            Space::new().width(16),
            line(t!("multi_rename.counter")),
            number(
                t!("multi_rename.counter_start"),
                &form.counter_start,
                Field::CounterStart,
                invalid
            ),
            number(
                t!("multi_rename.counter_step"),
                &form.counter_step,
                Field::CounterStep,
                invalid
            ),
            number(
                t!("multi_rename.counter_width"),
                &form.counter_width,
                Field::CounterWidth,
                invalid
            ),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    )
}

/// A counter field, with a word when it is no number.
fn number<'a>(
    label: &'static str,
    value: &'a str,
    field: Field,
    invalid: Option<Field>,
) -> Element<'a, Message> {
    let mut parts = row![line(label), field_sized(label, value, field, NUMBER_WIDTH)]
        .spacing(6)
        .align_y(Alignment::Center);
    if invalid == Some(field) {
        parts = parts.push(line(t!("multi_rename.not_a_number")));
    }
    parts.into()
}

/// The presets: `<Default>`, the rule last used, the saved ones; a name to save under.
fn presets(dialog: &MultiRenameDialog) -> Element<'_, Message> {
    let mut choices = vec![PresetChoice::Default];
    if dialog.last.is_some() {
        choices.push(PresetChoice::Last);
    }
    choices.extend(
        dialog
            .presets
            .iter()
            .map(|preset| PresetChoice::Named(preset.name.clone())),
    );
    let named = matches!(dialog.preset, PresetChoice::Named(_));
    let choose = |choice| wrap(MrMsg::Preset(choice));
    let moves = focus::moves(&choices, Some(&dialog.preset), &choose);
    labelled(
        t!("multi_rename.presets"),
        row![
            Element::from(focus::Stop::pick(
                Select::new(
                    t!("multi_rename.presets"),
                    choices,
                    Some(dialog.preset.clone()),
                    choose
                )
                .look(theme::cubes::choice())
                .width(220),
                t!("multi_rename.presets"),
                moves,
            )),
            line(t!("multi_rename.preset_name")),
            field(
                t!("multi_rename.preset_name"),
                &dialog.preset_name,
                Field::PresetName,
                ""
            ),
            layout::secondary_icon_button(
                Icon::Save,
                t!("multi_rename.preset_save"),
                Some(wrap(MrMsg::SavePreset))
            ),
            layout::secondary_icon_button(
                Icon::Rename,
                t!("multi_rename.preset_rename"),
                named.then(|| wrap(MrMsg::RenamePreset))
            ),
            layout::secondary_icon_button(
                Icon::Delete,
                t!("multi_rename.preset_delete"),
                named.then(|| wrap(MrMsg::DeletePreset))
            ),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    )
}

fn log(dialog: &MultiRenameDialog) -> Element<'_, Message> {
    let toggle = layout::check(t!("multi_rename.log"), dialog.log, true, |on| {
        wrap(MrMsg::Log(on))
    });
    indented(
        row![
            toggle,
            // field-label: the Log checkbox before it; the placeholder is a hint
            field(
                t!("multi_rename.log_path"),
                &dialog.log_path,
                Field::LogPath,
                t!("multi_rename.log_path")
            ),
            browse::button(PathField::RenameLog, &dialog.log_path, true),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    )
}

/// Where the preview and the last run stand.
fn status<'a>(
    dialog: &'a MultiRenameDialog,
    tokens: &'static Tokens,
    danger: Color,
) -> Element<'a, Message> {
    let (message, color) = match (&dialog.status, &dialog.preview) {
        (Status::Busy, _) => (t!("multi_rename.busy").to_owned(), tokens.text_secondary),
        (Status::Error(error), _) => (error.clone(), danger),
        (Status::Info(info), _) => (info.clone(), tokens.accent_text),
        (Status::None, Preview::Pending) => (
            t!("multi_rename.previewing").to_owned(),
            tokens.text_secondary,
        ),
        (Status::None, Preview::Reading { left }) => (
            t!("multi_rename.reading", count = *left),
            tokens.text_secondary,
        ),
        (Status::None, Preview::Failed(error)) if error.mask.is_none() => {
            (error.text.clone(), danger)
        }
        (Status::None, Preview::Ready { changes, conflicts }) if *conflicts > 0 => (
            Counted::now().rename_conflicts(*conflicts as u64, *changes as u64),
            danger,
        ),
        (Status::None, Preview::Ready { changes, .. }) => (
            Counted::now().rename_changes(*changes as u64, dialog.list.len() as u64),
            tokens.text_secondary,
        ),
        (Status::None, _) => (String::new(), tokens.text_secondary),
    };
    let log = if dialog.log_ready() {
        String::new()
    } else {
        t!("multi_rename.log_absolute").to_owned()
    };
    // Both wrap rather than leave the card.
    row![
        fit::prose(message).color(color),
        fit::prose(log).color(danger).width(Length::Shrink),
    ]
    .spacing(16)
    .into()
}

/// Move up and down at the left; Start (the primary), Undo and Close at the right.
fn buttons(dialog: &MultiRenameDialog) -> Element<'_, Message> {
    let idle = !dialog.busy();
    layout::button_row(
        Some(layout::primary_icon_button(
            Icon::Rename,
            t!("multi_rename.start"),
            dialog.can_start().then(|| wrap(MrMsg::Start)),
        )),
        [
            small_button(
                Icon::Undo,
                t!("multi_rename.undo"),
                idle.then_some(MrMsg::Undo),
            ),
            layout::secondary_icon_button(
                Icon::Close,
                t!("multi_rename.close"),
                Some(wrap(MrMsg::Close)),
            ),
        ],
        [
            small_button(
                Icon::MoveUp,
                t!("multi_rename.move_up"),
                Some(MrMsg::MoveUp),
            ),
            small_button(
                Icon::MoveDown,
                t!("multi_rename.move_down"),
                Some(MrMsg::MoveDown),
            ),
        ],
    )
}
