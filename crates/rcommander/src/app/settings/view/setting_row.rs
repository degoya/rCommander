//! One row of a schema page, drawn by its type: the label, the control, the help and whether it
//! waits for a restart (split from `view.rs` to keep it under 500 lines).
//!
//! The rows take access keys as the other dialogs' controls do (RC-080-16): each catalogue marks
//! a row's letter in its label with `&`, planned per page and tab so that no letter repeats there
//! nor takes one of the buttons beside the rows (`&Apply`, a page's own; `setting_row_tests.rs`
//! holds every language to it). A page with more rows than letters leaves its last rows without.
//! A switch toggles on its letter (`layout::check`); a field, a pick list or an option group gets
//! the keyboard by its caption's (`layout::caption`, `layout::keyed`). A row whose control is no
//! one stop ([`takes_key`]) keeps its label unmarked, and so does every row the Themes tab draws
//! by itself; whoever shows a label as plain text reads it without the mark
//! (`mnemonic::Label::parse`: the locked row, the note of an invalid value).

use iced::{
    Alignment, Element, Length,
    widget::{Column, pick_list, radio, row, text_input},
};
use rc_engine::{
    compare::preset::{Platform, Preset},
    settings::{
        COMPARE_ARGS_KEY, COMPARE_PRESET_KEY, COMPARE_TOOL_KEY, Choice, SettingKind, SettingPage,
        SettingSpec, UNRAR_PATH_KEY,
    },
    workspaces::ON_START_KEY,
};

use super::{hint, label};
use crate::{
    app::{
        Message,
        associations::AssocMsg,
        browse::{self, PathField},
        palette::workspaces::WorkspaceRow,
        settings::{
            SettingsMessage,
            draft::{Draft, Field},
            fonts_page, wrap,
        },
        workspaces::known,
    },
    i18n::{lookup, t},
    theme::{
        self, Tokens,
        ellipsis::middle_ellipsis,
        focus,
        icon::Icon,
        layout::{self, Labeled},
    },
};

/// The width of the start workspace's list: a workspace's name is longer than a shell's id.
const START_WIDTH: f32 = 320.0;

/// Whether a row of `kind` answers to the access key its label marks: its control is one stop
/// (a switch, an option group, a pick list, one text field) - not the ignore list's fields, the
/// colour rules, nor the associations' button, which has a letter of its own.
fn takes_key(kind: &SettingKind) -> bool {
    !matches!(
        kind,
        SettingKind::MaskLines { .. }
            | SettingKind::ColourRules { .. }
            | SettingKind::FileAssociations { .. }
            | SettingKind::Keymap { .. }
    )
}

/// One setting: its label, its control by type, its help and whether it waits for a restart.
pub(super) fn setting_row<'a>(
    spec: &'static SettingSpec,
    draft: &'a Draft,
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    let key = spec.key;
    if let Some(reason) = draft.locked(key) {
        return crate::app::settings::update_lock::row(spec, reason, tokens);
    }
    let name = lookup(spec.label);
    let text = text_of(draft, key);
    let edit = move |text: String| wrap(SettingsMessage::Edit(key, text));
    let enabled = applies(key, text_of(draft, COMPARE_PRESET_KEY));
    let control: Element<'a, Message> = match spec.kind {
        SettingKind::Bool { .. } => {
            let on = matches!(draft.field(key), Some(Field::Bool(true)));
            layout::check(name, on, true, move |on| {
                wrap(SettingsMessage::Toggle(key, on))
            })
        }
        SettingKind::Choice { choices, .. } => {
            let current = choices
                .iter()
                .find(|choice| choice.value == text)
                .map(|choice| choice.value);
            let choices = offered(key, choices, Platform::HERE);
            let radios = choices.iter().map(|choice| {
                radio(lookup(choice.label), choice.value, current, move |value| {
                    wrap(SettingsMessage::Edit(key, value.to_owned()))
                })
                .into()
            });
            // The group is one stop; the arrows choose, as in Windows.
            let values: Vec<&'static str> = choices.iter().map(|choice| choice.value).collect();
            let choose =
                move |value: &'static str| wrap(SettingsMessage::Edit(key, value.to_owned()));
            let moves = focus::moves(&values, current.as_ref(), &choose);
            let group = Column::with_children(radios).spacing(6);
            layout::keyed(focus::Stop::pick(group, key, moves), name)
        }
        SettingKind::Id { .. } => {
            let (options, width) = if key == ON_START_KEY {
                (start_choices(&known::rows(), text), START_WIDTH)
            } else {
                (shell_choices(draft.shells(), text), 240.0)
            };
            let chosen = options.iter().find(|option| option.0 == text).cloned();
            let choose = move |choice: Labeled<String>| wrap(SettingsMessage::Edit(key, choice.0));
            let moves = focus::moves(&options, chosen.as_ref(), &choose);
            let list = pick_list(options, chosen, choose).width(width);
            layout::keyed(focus::Stop::pick(list, key, moves), name)
        }
        SettingKind::Int { .. } => layout::keyed(
            focus::Stop::field(text_input("", text).on_input(edit).width(120), name),
            name,
        ),
        SettingKind::Path { .. } => row![
            layout::keyed(
                focus::Stop::field(
                    // The placeholder is a hint; the caption above names the field.
                    text_input(path_placeholder(spec.page), text)
                        .style(theme::text_field)
                        .on_input_maybe(enabled.then_some(edit))
                        .width(Length::Fill),
                    name,
                ),
                name,
            ),
            browse::button(PathField::Setting(spec), text, enabled),
        ]
        .spacing(6)
        .align_y(Alignment::Center)
        .into(),
        SettingKind::Font { .. } => fonts_page::control(key, name, draft, tokens),
        SettingKind::ColourRules { .. } => crate::app::settings::colours_page::rules(draft, tokens),
        // The rules are the window's to edit, beside the settings (RC-100-91).
        SettingKind::FileAssociations { .. } => layout::secondary_icon_button(
            Icon::Edit,
            t!("settings.associations.edit"),
            Some(Message::Associations(AssocMsg::Open)),
        ),
        // The ignore list, a field per line (RC-100-92).
        SettingKind::MaskLines { .. } => crate::app::settings::lines_field::lines(key, text),
        // The keymap's deviations are the Shortcuts tab's table (`tabs::shows`), never drawn here;
        // the themes and RC-100-43's colours are the Themes tab's (`themes_page.rs`).
        SettingKind::Colour { .. }
        | SettingKind::Theme { .. }
        | SettingKind::WslThemes { .. }
        | SettingKind::Extensions { .. }
        | SettingKind::Associations { .. }
        | SettingKind::Source { .. }
        | SettingKind::Proxy { .. }
        | SettingKind::Arguments { .. }
        | SettingKind::Drives { .. }
        | SettingKind::ScannerAddress { .. }
        | SettingKind::Keymap { .. } => layout::keyed(
            focus::Stop::field(
                text_input("", text)
                    .on_input_maybe(enabled.then_some(edit))
                    .width(240),
                name,
            ),
            name,
        ),
    };
    let mut rows = Column::new().spacing(4);
    if !matches!(spec.kind, SettingKind::Bool { .. }) {
        // The caption that gives its control the keyboard, its letter underlined while shown.
        rows = rows.push(if takes_key(&spec.kind) {
            layout::caption(name, None)
        } else {
            label(name).into()
        });
    }
    rows = rows.push(control).push(hint(lookup(spec.help), tokens));
    // The UnRAR program RAR archives open with, as found when the dialog opened (RC-120-08).
    if key == UNRAR_PATH_KEY {
        let found = draft.unrar_found().map_or_else(
            || t!("settings.unrar.not_found").to_owned(),
            |path| t!("settings.unrar.found", path = path),
        );
        rows = rows.push(hint(found, tokens));
    }
    if key == COMPARE_PRESET_KEY
        && let Some(tool) = Preset::from_setting(text).filter(|tool| !tool.runs_on(Platform::HERE))
    {
        rows = rows.push(hint(
            t!("settings.compare.other_system", tool = tool.name()),
            tokens,
        ));
    }
    if spec.restart {
        rows = rows.push(hint(t!("settings.restart_note"), tokens));
    }
    rows.into()
}

/// Whether the row `key` counts: the compare program and its arguments only while no named tool
/// is chosen (RC-120-72).
fn applies(key: &str, preset: &str) -> bool {
    ![COMPARE_TOOL_KEY, COMPARE_ARGS_KEY].contains(&key) || Preset::from_setting(preset).is_none()
}

/// The choices of `key` this system has: of the compare tools those that exist for it.
fn offered(key: &str, choices: &'static [Choice], platform: Platform) -> Vec<&'static Choice> {
    choices
        .iter()
        .filter(|choice| {
            key != COMPARE_PRESET_KEY
                || Preset::from_setting(choice.value).is_none_or(|tool| tool.runs_on(platform))
        })
        .collect()
}

/// What an empty path field shows: the home folder, or for a program that none is set.
fn path_placeholder(page: SettingPage) -> &'static str {
    match page {
        SettingPage::Programs => t!("settings.not_set"),
        _ => t!("settings.home_folder"),
    }
}

/// The text of a field; empty for a switch.
fn text_of<'a>(draft: &'a Draft, key: &str) -> &'a str {
    match draft.field(key) {
        Some(Field::Text(text)) => text.as_str(),
        _ => "",
    }
}

/// The shells by their id, the empty one for "the first shell found"; a stored one that is not
/// installed stays in the list.
fn shell_choices(shells: &[String], stored: &str) -> Vec<Labeled<String>> {
    let mut options = vec![Labeled(String::new(), t!("settings.shell_auto").to_owned())];
    options.extend(shells.iter().map(|id| Labeled(id.clone(), id.clone())));
    if options.iter().all(|option| option.0 != stored) {
        options.push(Labeled(stored.to_owned(), stored.to_owned()));
    }
    options
}

/// The workspaces for the start (RC-120-79): none first, then each by its name. A stored one that
/// was deleted since stays in the list and says so, so that the row shows what is stored.
fn start_choices(workspaces: &[WorkspaceRow], stored: &str) -> Vec<Labeled<String>> {
    let mut options = vec![Labeled(
        String::new(),
        t!("settings.start_workspace.none").to_owned(),
    )];
    options.extend(workspaces.iter().map(|row| {
        let name = middle_ellipsis(&row.name, START_WIDTH - 50.0, theme::TEXT_SIZE);
        Labeled(row.id.to_string(), name.into_owned())
    }));
    if options.iter().all(|option| option.0 != stored) {
        let gone = t!("settings.start_workspace.gone", id = stored);
        options.push(Labeled(stored.to_owned(), gone));
    }
    options
}

#[cfg(test)]
#[path = "setting_row_tests.rs"]
mod tests;
