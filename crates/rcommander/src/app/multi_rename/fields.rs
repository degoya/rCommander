//! Content plugins' fields in the masks (RC-130-02): the list beside the placeholders that inserts
//! `[=prefix.field.unit]`, one entry per unit and named in the plugin's words, and the preview that
//! goes on while their values are read.
//!
//! The fields are asked for once, off the window's thread, when the dialog opens; without a
//! content plugin the list is not there. A preview waits only a moment for the values
//! ([`FIRST_WAIT`]) and shows what it has; an entry whose value is still to come says so in its row
//! and keeps Start off. The dialog then asks again by itself, each time waiting twice as long -
//! what was read is kept, so every round gets further, and a file that takes its time is not
//! started over for ever.

use std::{fmt, sync::Arc};

use iced::Element;
use rc_engine::{Engine, PluginField, columns::ContentCatalogue};
use rcubes::float::Select;

use super::{Answer, Call, MrMsg, MultiRenameDialog, controls::wrap};
use crate::{
    app::{
        Message,
        resize::{field_label, fields_language},
    },
    i18n::t,
    theme::{self, focus},
};

/// How long the first preview of an input waits for the values, in milliseconds.
pub(super) const FIRST_WAIT: u64 = 250;

/// A plugin's field in the list: what it inserts and what it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldPlaceholder {
    /// `[=image.width.px]`.
    pub text: String,
    /// `Image facts: Width (px)`.
    meaning: String,
}

impl fmt::Display for FieldPlaceholder {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}  {}", self.text, self.meaning)
    }
}

/// The fields of `catalogue` a mask can name, one entry per unit; those of two plugins that share
/// a prefix are left out, as the engine would not guess either.
pub(super) fn placeholders(catalogue: &ContentCatalogue) -> Vec<FieldPlaceholder> {
    let mut offered = Vec::new();
    for plugin in &catalogue.plugins {
        for info in &plugin.fields {
            let units: Vec<_> = if info.units.is_empty() {
                vec![None]
            } else {
                info.units.iter().map(Some).collect()
            };
            for unit in units {
                let key = unit.map(|unit| unit.key.as_str());
                let name = PluginField::new(&plugin.id, &info.key, key)
                    .ok()
                    .and_then(|field| catalogue.name_of(&field))
                    .filter(|name| catalogue.named(name).is_some());
                let Some(name) = name else {
                    continue;
                };
                offered.push(FieldPlaceholder {
                    text: format!("[={name}]"),
                    meaning: t!(
                        "settings.columns.plugin_field",
                        plugin = plugin.name,
                        field = field_label(info, unit)
                    ),
                });
            }
        }
    }
    offered
}

/// The enabled plugins' fields, named in the window's language.
pub(super) async fn offered(engine: &Engine) -> Answer {
    engine.name_fields_in(fields_language());
    Answer::Fields(engine.content_plugins().await)
}

/// The list of the plugins' fields; `None` without one. While a name list stands in for the
/// masks it inserts nothing, as the list of the other placeholders.
pub(super) fn picker(offered: &[FieldPlaceholder]) -> Option<Element<'_, Message>> {
    if offered.is_empty() {
        return None;
    }
    let insert = |field: FieldPlaceholder| wrap(MrMsg::InsertField(field.text));
    let list = Select::new(
        t!("multi_rename.plugin_fields"),
        offered,
        None::<FieldPlaceholder>,
        insert,
    )
    .look(theme::cubes::choice())
    .placeholder(t!("multi_rename.plugin_fields"))
    .width(260);
    Some(focus::pick(
        list,
        t!("multi_rename.plugin_fields"),
        offered,
        None,
        insert,
    ))
}

impl MultiRenameDialog {
    /// The preview of the same input once more, waiting longer for the values still missing.
    pub(super) fn read_on(&mut self) -> Option<Call> {
        self.wait = self.wait.saturating_mul(2);
        let request = self.request().ok()?;
        Some(Call::Preview {
            generation: self.generation,
            latest: Arc::clone(&self.latest),
            debounce: false,
            request,
        })
    }
}

#[cfg(test)]
#[path = "fields_tests.rs"]
mod tests;
