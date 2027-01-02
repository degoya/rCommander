//! The row "Plugin field" of the second tab (RC-130-01): the field, and once one is chosen its
//! comparison and its value - typed, or chosen where the field has choices.

use std::fmt;

use iced::{Alignment, Element, Length, widget::row};
use rc_engine::{
    columns::{ContentLabel, FieldType},
    search::FieldCompare,
};
use rcubes::{float::Select, focus::Marked};

use super::{field, wrap};
use crate::{
    app::{
        Message,
        search::{Field, SearchDialog, SearchMsg, plugin::PluginOffer},
    },
    i18n::t,
    theme::{self, fit::line, focus, layout},
};

/// An entry of the field list: a field, or no condition.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Offer {
    offer: Option<PluginOffer>,
    /// Chosen, but its plugin is off or gone.
    missing: bool,
}

impl fmt::Display for Offer {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.offer {
            None => formatter.write_str(t!("search.plugin_any")),
            Some(offer) if self.missing => {
                formatter.write_str(&t!("column.unavailable", column = offer.label))
            }
            Some(offer) => formatter.write_str(&offer.label),
        }
    }
}

/// A comparison as the list shows it: its sign, or its word.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Comparison(FieldCompare);

impl fmt::Display for Comparison {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self.0 {
            FieldCompare::Contains => t!("search.plugin_contains"),
            compare => compare.as_str(),
        })
    }
}

/// A value to choose, by its name.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Choice(ContentLabel);

impl fmt::Display for Choice {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0.label)
    }
}

/// The condition's controls.
pub(super) fn condition(dialog: &SearchDialog) -> Element<'_, Message> {
    let form = &dialog.form;
    let on_offer = dialog.fields.as_deref().unwrap_or_default();
    if form.plugin.is_none() && dialog.fields.is_some() && on_offer.is_empty() {
        return line(t!("search.plugin_none")).into();
    }
    let missing = form.plugin.as_ref().is_some_and(|chosen| {
        dialog.fields.is_some() && !on_offer.iter().any(|offer| offer.name == chosen.name)
    });
    let chosen = Offer {
        offer: form.plugin.clone(),
        missing,
    };
    let mut offers: Vec<Offer> = std::iter::once(None)
        .chain(on_offer.iter().cloned().map(Some))
        .map(|offer| Offer {
            offer,
            missing: false,
        })
        .collect();
    // Also while the fields are still being read.
    if !offers.contains(&chosen) {
        offers.push(chosen.clone());
    }
    let choose = |offer: Offer| wrap(SearchMsg::PluginField(offer.offer.map(Box::new)));
    let label = t!("search.plugin_field");
    let moves = focus::moves(&offers, Some(&chosen), &choose);
    let fields = Select::new(Marked::parse(label), offers, Some(chosen), choose)
        .look(theme::cubes::choice())
        .width(260);
    let mut controls = row![layout::keyed(
        focus::Stop::pick(fields, label, moves),
        label
    )]
    .spacing(8)
    .align_y(Alignment::Center);
    if let Some(offer) = &form.plugin {
        controls = controls
            .push(comparison(offer, form.plugin_compare))
            .push(layout::caption(t!("search.plugin_value"), None))
            .push(value(offer, &form.plugin_value));
    }
    controls.into()
}

fn comparison<'a>(offer: &PluginOffer, compare: FieldCompare) -> Element<'a, Message> {
    let fitting: Vec<Comparison> = FieldCompare::fitting(offer.kind)
        .iter()
        .copied()
        .map(Comparison)
        .collect();
    let choose = |compare: Comparison| wrap(SearchMsg::PluginCompare(compare.0));
    let moves = focus::moves(&fitting, Some(&Comparison(compare)), &choose);
    let list = Select::new(
        t!("search.plugin_compare"),
        fitting,
        Some(Comparison(compare)),
        choose,
    )
    .look(theme::cubes::choice())
    .width(110);
    focus::Stop::pick(list, t!("search.plugin_compare"), moves).into()
}

fn value<'a>(offer: &PluginOffer, typed: &'a str) -> Element<'a, Message> {
    let label = t!("search.plugin_value");
    let values: Vec<Choice> = offer.values().into_iter().map(Choice).collect();
    if values.is_empty() {
        let hint = match offer.kind {
            FieldType::Date | FieldType::Datetime => t!("search.date_format"),
            _ => "",
        };
        return field(typed, Field::PluginValue, hint, label);
    }
    let chosen = values.iter().find(|value| value.0.key == typed).cloned();
    let choose = |choice: Choice| wrap(SearchMsg::Text(Field::PluginValue, choice.0.key));
    let moves = focus::moves(&values, chosen.as_ref(), &choose);
    let list = Select::new(Marked::parse(label), values, chosen, choose)
        .look(theme::cubes::choice())
        .width(Length::Fill);
    layout::keyed(focus::Stop::pick(list, label, moves), label)
}
