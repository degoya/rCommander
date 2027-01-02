//! A setting of one entry per line - the ignore list (RC-100-92, `SettingKind::MaskLines`) - as a
//! column of one-line fields: each line its own field, an empty one below for the next. A line
//! emptied goes; the engine trims the lines and drops blank ones when the setting is stored.
//!
//! "Add selected" below the fields adds what the active panel has selected - or the entry under
//! its cursor -, each once: on this computer's disks as its whole path, which hides that entry
//! alone; elsewhere (a server, an archive) as its name, as a path counts on this computer only.

use iced::{Element, Length, widget::Column};
use rc_vfs::BackendId;
use rcubes::input;

use super::{SettingsMessage, draft::Field, wrap};
use crate::{
    app::{App, Effect, Message, panel::Pane},
    i18n::t,
    theme::{self, icon::Icon, layout},
};

/// The fields of the setting `key`, named `label`, whose value is `text`, and "Add selected" below
/// them.
pub fn lines<'a>(key: &'static str, label: &str, text: &str) -> Element<'a, Message> {
    let mut shown: Vec<String> = text
        .split('\n')
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect();
    shown.push(String::new());
    let fields = shown.iter().enumerate().map(|(at, line)| {
        let all = shown.clone();
        // field-label: the setting's label in its row (`settings::view::setting_row`)
        input::field(label, line.clone())
            .look(theme::cubes::window_field())
            .on_input(move |typed| wrap(SettingsMessage::Edit(key, joined(&all, at, &typed))))
            .width(Length::Fill)
            .into()
    });
    let add = layout::secondary_icon_button(
        Icon::Add,
        t!("settings.add_selected"),
        Some(wrap(SettingsMessage::AddSelected(key))),
    );
    Column::with_children(fields).push(add).spacing(4).into()
}

/// `lines` with line `at` as `typed`: the value the setting takes, empty lines dropped.
fn joined(lines: &[String], at: usize, typed: &str) -> String {
    let mut lines = lines.to_vec();
    match lines.get_mut(at) {
        Some(line) => typed.clone_into(line),
        None => lines.push(typed.to_owned()),
    }
    lines.retain(|line| !line.is_empty());
    lines.join("\n")
}

/// The value `text` with `added` after its lines, each line once - case ignored, as the ignore
/// list compares - and no empty one.
fn with_lines(text: &str, added: &[String]) -> String {
    let mut lines: Vec<String> = text
        .split('\n')
        .filter(|line| !line.trim().is_empty())
        .map(str::to_owned)
        .collect();
    for line in added {
        let known = lines
            .iter()
            .any(|kept| kept.trim().to_lowercase() == line.to_lowercase());
        if !known {
            lines.push(line.clone());
        }
    }
    lines.join("\n")
}

/// What "Add selected" takes of `pane`: its selected entries, else the one under its cursor
/// (none on `..`); on this computer's disks each as its whole path, elsewhere as its name.
fn selected_lines(pane: &Pane) -> Vec<String> {
    let state = &pane.state;
    let names: Vec<String> = if state.selection.is_empty() {
        state
            .cursor_entry()
            .filter(|_| !pane.on_parent())
            .map(|entry| vec![entry.name.clone()])
            .unwrap_or_default()
    } else {
        state.selection.iter().cloned().collect()
    };
    if state.path.backend != BackendId::Local {
        return names;
    }
    names
        .iter()
        .map(|name| {
            let path = state.path.path.join(name).display().to_string();
            // A long path's prefix is no part of what the list compares.
            let short = path.strip_prefix(r"\\?\").map(str::to_owned);
            short.unwrap_or(path)
        })
        .collect()
}

impl App {
    /// "Add selected": the active panel's entries join the lines of the setting being edited;
    /// any other message back.
    pub(super) fn lines_message(
        &mut self,
        message: SettingsMessage,
    ) -> Result<Vec<Effect>, SettingsMessage> {
        let SettingsMessage::AddSelected(key) = message else {
            return Err(message);
        };
        let Some(draft) = self
            .settings
            .as_ref()
            .and_then(|dialog| dialog.draft.as_ref())
        else {
            return Ok(Vec::new());
        };
        let text = match draft.field(key) {
            Some(Field::Text(text)) => text.clone(),
            _ => String::new(),
        };
        let added = selected_lines(self.pane(self.active));
        if added.is_empty() {
            return Ok(Vec::new());
        }
        let edit = SettingsMessage::Edit(key, with_lines(&text, &added));
        Ok(self.settings_message(edit))
    }
}

#[cfg(test)]
#[path = "lines_field_tests.rs"]
mod tests;
