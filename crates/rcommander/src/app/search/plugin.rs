//! The condition on a content plugin's field (RC-130-01) as the dialog's Advanced tab has it: the
//! fields the enabled plugins offer, read off the window's thread when the tab is shown, and
//! what the form keeps of the one chosen. The engine names the fields and compares the values.

use iced::Task;
use rc_engine::{
    columns::{ContentCatalogue, ContentLabel, FieldType},
    search::{FieldCompare, FieldQuery, OfferedField, offered_fields},
};

use super::{Field, Form, SearchMsg};
use crate::{
    app::{App, Effect, Message, resize::field_label},
    format,
    i18n::t,
};

/// A field on offer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginOffer {
    /// What the search calls it: `image.width.px`.
    pub name: String,
    /// `Image facts: Width (px)`.
    pub label: String,
    pub kind: FieldType,
    choices: Vec<ContentLabel>,
    /// Of a saved search, the plugins' fields not read yet or its plugin not there: only the name
    /// is known (RC-130-75).
    unread: bool,
}

impl PluginOffer {
    /// The field `name` of a saved search before the plugins' fields are read; its value is a text
    /// that is passed on as it is.
    pub(super) fn unread(name: &str, compare: FieldCompare) -> Self {
        let text = FieldCompare::fitting(FieldType::Text).contains(&compare);
        Self {
            name: name.to_owned(),
            label: name.to_owned(),
            kind: if text {
                FieldType::Text
            } else {
                FieldType::Integer
            },
            choices: Vec::new(),
            unread: true,
        }
    }

    fn new(offered: &OfferedField<'_>) -> Self {
        Self {
            name: offered.name.clone(),
            label: t!(
                "settings.columns.plugin_field",
                plugin = offered.plugin.name,
                field = field_label(offered.field, offered.unit)
            ),
            kind: offered.field.kind,
            choices: offered.field.choices.clone(),
            unread: false,
        }
    }

    /// The values to choose from; empty for a field whose value is typed.
    pub fn values(&self) -> Vec<ContentLabel> {
        let value = |key: &str, label: &str| ContentLabel {
            key: key.to_owned(),
            label: label.to_owned(),
        };
        match self.kind {
            FieldType::Boolean => vec![
                value("true", t!("column.value.yes")),
                value("false", t!("column.value.no")),
            ],
            FieldType::Choice => self.choices.clone(),
            _ => Vec::new(),
        }
    }
}

/// The fields of `catalogue` for the pick list.
pub(super) fn offers(catalogue: &ContentCatalogue) -> Vec<PluginOffer> {
    offered_fields(catalogue)
        .map(|offered| PluginOffer::new(&offered))
        .collect()
}

/// The offer a search calls `field`: by its name, or without its unit the first one.
pub(super) fn offer_of<'a>(offers: &'a [PluginOffer], field: &str) -> Option<&'a PluginOffer> {
    let field = field.trim();
    let first_unit = |offer: &&PluginOffer| {
        offer
            .name
            .strip_prefix(field)
            .is_some_and(|unit| unit.starts_with('.') && !unit[1..].contains('.'))
    };
    offers
        .iter()
        .find(|offer| offer.name == field)
        .or_else(|| offers.iter().find(first_unit))
}

impl Form {
    /// The field of a saved search as the plugins offer it, now that `offers` are read. The
    /// comparison and the value stay what was saved; one whose plugin is not there stays unread.
    pub(super) fn read_plugin(&mut self, offers: &[PluginOffer]) {
        let Some(unread) = self.plugin.as_ref().filter(|offer| offer.unread) else {
            return;
        };
        if let Some(offer) = offer_of(offers, &unread.name) {
            if offer.kind == FieldType::Float {
                self.plugin_value = format::shown_decimal(&self.plugin_value);
            }
            self.plugin = Some(offer.clone());
        }
    }

    /// Takes `offer` as the field asked for, `None` for no condition. The comparison and the value
    /// stay while they can mean the same.
    pub(super) fn choose_plugin(&mut self, offer: Option<PluginOffer>) {
        if let Some(offer) = &offer {
            if !FieldCompare::fitting(offer.kind).contains(&self.plugin_compare) {
                self.plugin_compare = FieldCompare::default();
            }
            let same = self
                .plugin
                .as_ref()
                .is_some_and(|before| before.kind == offer.kind && before.choices == offer.choices);
            if !same {
                self.plugin_value = offer
                    .values()
                    .into_iter()
                    .next()
                    .map(|value| value.key)
                    .unwrap_or_default();
            }
        }
        self.plugin = offer;
    }

    /// The condition, `None` without a field.
    ///
    /// # Errors
    ///
    /// No value is typed; one that does not fit the field is the engine's to refuse.
    pub(super) fn plugin_query(&self) -> Result<Option<FieldQuery>, Field> {
        let Some(offer) = &self.plugin else {
            return Ok(None);
        };
        if self.plugin_value.trim().is_empty() {
            return Err(Field::PluginValue);
        }
        // Typed as the column shows it.
        let value = if offer.kind == FieldType::Float {
            format::typed_fraction(&self.plugin_value)
        } else {
            self.plugin_value.clone()
        };
        Ok(Some(FieldQuery {
            field: offer.name.clone(),
            compare: self.plugin_compare,
            value,
        }))
    }
}

impl App {
    /// The plugins' fields read for the Advanced tab, each time it is shown: they are kept by the
    /// engine until the plugins change.
    pub(super) fn search_fields(&self) -> Vec<Effect> {
        let read: Task<Message> =
            self.read_content_fields(|catalogue| Message::Search(SearchMsg::Fields(catalogue)));
        vec![Effect::Task(read)]
    }
}

#[cfg(test)]
#[path = "plugin_tests.rs"]
mod tests;
