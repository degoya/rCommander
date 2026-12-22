//! The fields a column of the editor can show: rCommander's own, then those of the enabled content
//! plugins (RC-120-42) as `Image facts: Width (cm)`, one entry per unit. A column whose plugin or
//! field is not there keeps it as an entry of its own, so that opening the editor changes nothing.

use std::{borrow::Cow, fmt};

use rc_engine::{
    Align, Field, PluginField,
    columns::{ContentCatalogue, FieldType},
};

use crate::{app::resize::field_label, i18n::t};

/// A field in the pick list, shown by its name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct FieldChoice {
    pub field: Field,
    name: Cow<'static, str>,
}

impl fmt::Display for FieldChoice {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.name)
    }
}

/// A field's name in the window's language.
fn own_name(field: Field) -> &'static str {
    match field {
        Field::Name => t!("column.field.name"),
        Field::Ext => t!("column.field.ext"),
        Field::Size => t!("column.field.size"),
        Field::Packed => t!("column.field.packed"),
        Field::Modified => t!("column.field.modified"),
        Field::Created => t!("column.field.created"),
        Field::Accessed => t!("column.field.accessed"),
        Field::Attributes => t!("column.field.attributes"),
        Field::Rights => t!("column.field.rights"),
        Field::Owner => t!("column.field.owner"),
        Field::Group => t!("column.field.group"),
        Field::Comment => t!("column.field.comment"),
        Field::Git => t!("column.field.git"),
        // Named by its plugin.
        Field::Plugin(_) => "",
    }
}

/// The fields on offer with those of `plugins`, and `chosen` among them.
pub(super) fn choices(
    chosen: Field,
    plugins: &ContentCatalogue,
) -> (Vec<FieldChoice>, FieldChoice) {
    let mut choices: Vec<FieldChoice> = Field::ALL
        .into_iter()
        .map(|field| FieldChoice {
            field,
            name: Cow::Borrowed(own_name(field)),
        })
        .collect();
    for plugin in &plugins.plugins {
        for info in &plugin.fields {
            let units: Vec<_> = if info.units.is_empty() {
                vec![None]
            } else {
                info.units.iter().map(Some).collect()
            };
            for unit in units {
                let unit_key = unit.map(|unit| unit.key.as_str());
                let Ok(field) = PluginField::new(&plugin.id, &info.key, unit_key) else {
                    continue;
                };
                choices.push(FieldChoice {
                    field: Field::Plugin(field),
                    name: Cow::Owned(t!(
                        "settings.columns.plugin_field",
                        plugin = plugin.name,
                        field = field_label(info, unit)
                    )),
                });
            }
        }
    }
    let found = choices
        .iter()
        .find(|choice| choice.field == chosen)
        .cloned();
    let chosen = found.unwrap_or_else(|| {
        let missing = FieldChoice {
            field: chosen,
            name: Cow::Owned(missing_name(chosen, plugins)),
        };
        choices.push(missing.clone());
        missing
    });
    (choices, chosen)
}

/// The name of a plugin's field that is not on offer: as its plugin has it where only the unit
/// was left out, else its key marked as unavailable.
fn missing_name(field: Field, plugins: &ContentCatalogue) -> String {
    let Field::Plugin(field) = field else {
        return own_name(field).to_owned();
    };
    match plugins.find(&field) {
        Some((info, unit)) => field_label(info, unit),
        None => t!("column.unavailable", column = field.field()),
    }
}

/// The alignment a new column of `field` starts with: a plugin's numbers to the right too.
pub(super) fn default_align(field: Field, plugins: &ContentCatalogue) -> Align {
    let Field::Plugin(of_plugin) = field else {
        return field.default_align();
    };
    match plugins.find(&of_plugin) {
        Some((info, _)) if matches!(info.kind, FieldType::Integer | FieldType::Float) => {
            Align::Right
        }
        _ => Align::Left,
    }
}

#[cfg(test)]
#[path = "fields_tests.rs"]
mod tests;
