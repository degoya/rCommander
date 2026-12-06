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

use std::fmt;

use iced::{
    Alignment, Element, Length,
    widget::{Column, pick_list, radio, row, text_input},
};
use rc_engine::settings::{SettingKind, SettingPage, SettingSpec, UNRAR_PATH_KEY};

use super::{hint, label};
use crate::{
    app::{
        Message,
        associations::AssocMsg,
        browse::{self, PathField},
        settings::{
            SettingsMessage,
            draft::{Draft, Field},
            fonts_page, wrap,
        },
    },
    i18n::{lookup, t},
    theme::{self, Tokens, focus, icon::Icon, layout},
};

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
            let mut options = vec![ShellChoice(String::new())];
            options.extend(draft.shells().iter().cloned().map(ShellChoice));
            let chosen = ShellChoice(text.to_owned());
            let choose = move |choice: ShellChoice| wrap(SettingsMessage::Edit(key, choice.0));
            let moves = focus::moves(&options, Some(&chosen), &choose);
            let list = pick_list(options, Some(chosen), choose).width(240);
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
                        .on_input(edit)
                        .width(Length::Fill),
                    name,
                ),
                name,
            ),
            browse::button(PathField::Setting(spec), text, true),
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
        | SettingKind::Keymap { .. } => layout::keyed(
            focus::Stop::field(text_input("", text).on_input(edit).width(240), name),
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
    if spec.restart {
        rows = rows.push(hint(t!("settings.restart_note"), tokens));
    }
    rows.into()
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

/// A shell id in the list, the empty one for "the first shell found".
#[derive(Debug, Clone, PartialEq, Eq)]
struct ShellChoice(String);

impl fmt::Display for ShellChoice {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.0.is_empty() {
            formatter.write_str(t!("settings.shell_auto"))
        } else {
            formatter.write_str(&self.0)
        }
    }
}

#[cfg(test)]
#[path = "setting_row_tests.rs"]
mod tests;
