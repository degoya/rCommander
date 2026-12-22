//! A column a content plugin fills (RC-120-42): what its header says and how a value is written.
//! Numbers stand as they are, ungrouped, a fraction with the language's decimal mark and three
//! places at most; a day and an instant as the list's dates; a choice in the plugin's words.

use rc_engine::{
    PluginField,
    columns::{ContentCatalogue, ContentValue, ContentValues},
};

use super::{columns::Column, shown::Shown};
use crate::{app::resize::field_label, i18n::t, theme::ellipsis};

/// The values a panel has of its plugin columns, and the words for them.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct PluginCells<'a> {
    pub values: Option<&'a ContentValues>,
    pub catalogue: Option<&'a ContentCatalogue>,
}

impl PluginCells<'_> {
    /// The text of `field` in the row of the entry `name`; nothing until its value is there.
    pub(super) fn text(self, name: &str, field: &PluginField) -> String {
        let Some(value) = self.values.and_then(|values| values.get(name, field)) else {
            return String::new();
        };
        match value {
            ContentValue::Integer(number) => number.to_string(),
            ContentValue::Float(number) => crate::format::fraction(*number),
            ContentValue::Date(day) => {
                crate::format::written_day(day).unwrap_or_else(|| day.clone())
            }
            ContentValue::Time(time) => time.clone(),
            ContentValue::Datetime(at) => at
                .parse::<jiff::Timestamp>()
                .map_or_else(|_| at.clone(), crate::format::instant),
            ContentValue::Boolean(true) => t!("column.value.yes").to_owned(),
            ContentValue::Boolean(false) => t!("column.value.no").to_owned(),
            ContentValue::Choice(at) => self.choice(field, *at).unwrap_or_default(),
            // The file's own words: nothing in them breaks the line or turns its direction.
            ContentValue::Text(text) => ellipsis::visible(text).into_owned(),
        }
    }

    fn choice(self, field: &PluginField, at: u32) -> Option<String> {
        let (info, _) = self.catalogue?.find(field)?;
        let choice = info.choices.get(usize::try_from(at).ok()?)?;
        Some(choice.label.clone())
    }
}

/// `shown` with its plugin columns named: the person's title, else the field in the plugin's
/// words with its unit. A column whose plugin or field is not there says so (`notice`); before
/// the plugins' fields are read it has its key.
pub(super) fn named(mut shown: Vec<Shown>, catalogue: Option<&ContentCatalogue>) -> Vec<Shown> {
    for column in &mut shown {
        let Column::Plugin(field) = column.column else {
            continue;
        };
        let found = catalogue.and_then(|catalogue| catalogue.find(&field));
        let title = column.title.take().unwrap_or_else(|| {
            found.map_or_else(
                || field.field().to_owned(),
                |(info, unit)| field_label(info, unit),
            )
        });
        column.notice = match catalogue {
            Some(catalogue) if found.is_none() => {
                Some(if catalogue.plugin(field.plugin()).is_none() {
                    t!("column.plugin_off")
                } else {
                    t!("column.plugin_field_gone")
                })
            }
            _ => None,
        };
        column.title = Some(if column.notice.is_some() {
            t!("column.unavailable", column = title)
        } else {
            title
        });
    }
    shown
}

#[cfg(test)]
#[path = "plugin_cell_tests.rs"]
mod tests;
