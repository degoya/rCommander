//! The plugin field of the Advanced tab: what is on offer, what the form makes of it and how the
//! row is walked.

use std::sync::Arc;

use rc_engine::columns::{ContentFieldInfo, ContentPluginInfo};

use super::*;
use crate::{
    app::{
        field_walk::probe::{Screen, harness, walk_round},
        harness::Harness,
        search::{self, Run, Tab},
    },
    theme,
};

const ID: &str = "0193d3a0-1111-7abc-8def-0123456789ab";

fn label(key: &str) -> ContentLabel {
    ContentLabel {
        key: key.to_owned(),
        label: key.to_uppercase(),
    }
}

fn catalogue() -> ContentCatalogue {
    let field = |key: &str, kind, units: &[&str], choices: &[&str]| ContentFieldInfo {
        key: key.to_owned(),
        label: key.to_uppercase(),
        kind,
        units: units.iter().copied().map(label).collect(),
        choices: choices.iter().copied().map(label).collect(),
        descending: false,
    };
    ContentCatalogue {
        plugins: vec![ContentPluginInfo {
            id: ID.to_owned(),
            name: "Facts".to_owned(),
            version: "1.0.0".to_owned(),
            prefix: "facts".to_owned(),
            matching: rc_plugin_host::MatchSection::default(),
            fields: vec![
                field("width", FieldType::Integer, &["px", "cm"], &[]),
                field("author", FieldType::Text, &[], &[]),
                field("layout", FieldType::Choice, &[], &["wide", "tall"]),
                field("ratio", FieldType::Float, &[], &[]),
                field("animated", FieldType::Boolean, &[], &[]),
            ],
        }],
    }
}

fn offer(name: &str) -> PluginOffer {
    offers(&catalogue())
        .into_iter()
        .find(|offer| offer.name == name)
        .expect("on offer")
}

#[test]
fn every_field_is_on_offer_once_per_unit() {
    let offers = offers(&catalogue());
    let names: Vec<&str> = offers.iter().map(|offer| offer.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "facts.width.px",
            "facts.width.cm",
            "facts.author",
            "facts.layout",
            "facts.ratio",
            "facts.animated"
        ]
    );
    assert_eq!(offers[0].label, "Facts: WIDTH (PX)");
}

#[test]
fn the_condition_reaches_the_query() {
    let mut form = Form::starting_in(String::new());
    assert_eq!(form.query().expect("a query").field, None);
    form.choose_plugin(Some(offer("facts.width.px")));
    assert_eq!(form.query(), Err(Field::PluginValue), "no value yet");
    form.plugin_compare = FieldCompare::GreaterOrEqual;
    form.plugin_value = "1920".to_owned();
    let field = form.query().expect("a query").field.expect("a condition");
    assert_eq!(
        (field.field.as_str(), field.compare, field.value.as_str()),
        ("facts.width.px", FieldCompare::GreaterOrEqual, "1920")
    );
    form.choose_plugin(None);
    assert_eq!(form.query().expect("a query").field, None);
}

/// Another field keeps what can mean the same and drops the rest.
#[test]
fn another_field_takes_a_comparison_and_a_value_that_fit_it() {
    let mut form = Form::starting_in(String::new());
    form.choose_plugin(Some(offer("facts.width.px")));
    form.plugin_compare = FieldCompare::Less;
    form.plugin_value = "10".to_owned();
    form.choose_plugin(Some(offer("facts.width.cm")));
    assert_eq!(
        (form.plugin_compare, form.plugin_value.as_str()),
        (FieldCompare::Less, "10")
    );
    form.choose_plugin(Some(offer("facts.layout")));
    assert_eq!(
        (form.plugin_compare, form.plugin_value.as_str()),
        (FieldCompare::Equal, "wide"),
        "the first choice"
    );
    form.choose_plugin(Some(offer("facts.animated")));
    assert_eq!(form.plugin_value, "true");
    form.choose_plugin(Some(offer("facts.author")));
    assert_eq!(form.plugin_value, "");
}

async fn send(harness: &mut Harness, message: SearchMsg) {
    harness.send(Message::Search(message)).await;
}

/// The Advanced tab walks its ring with no condition, with a typed value, with a chosen one and
/// with a field whose plugin went.
#[tokio::test]
async fn the_row_is_walked_with_every_kind_of_value() {
    let (_root, mut harness) = harness().await;
    harness.press("Alt+F7").await;
    send(&mut harness, SearchMsg::Tab(Tab::Advanced)).await;
    let mut counts = Vec::new();
    for (fields, chosen) in [
        (ContentCatalogue::default(), None),
        (catalogue(), None),
        (catalogue(), Some(offer("facts.author"))),
        (catalogue(), Some(offer("facts.layout"))),
        (ContentCatalogue::default(), Some(offer("facts.layout"))),
    ] {
        send(&mut harness, SearchMsg::Fields(Arc::new(fields))).await;
        send(&mut harness, SearchMsg::PluginField(chosen.map(Box::new))).await;
        let dialog = harness.app.search.as_ref().expect("the dialog");
        let mut screen = Screen::new(search::overlay(dialog, theme::tokens(false))).await;
        counts.push(walk_round(&mut screen, "find files, advanced").len());
    }
    assert_eq!(counts[1], counts[0] + 1, "the field list");
    assert_eq!(counts[2], counts[1] + 2, "the comparison and the value");
    assert_eq!(counts[3], counts[2]);
    assert_eq!(counts[4], counts[3], "a missing plugin keeps its field");
}

#[tokio::test]
async fn an_empty_value_keeps_the_search_from_starting() {
    let (_root, mut harness) = harness().await;
    harness.press("Alt+F7").await;
    let chosen = Some(Box::new(offer("facts.width.px")));
    send(&mut harness, SearchMsg::PluginField(chosen)).await;
    send(&mut harness, SearchMsg::Start).await;
    let dialog = harness.app.search.as_ref().expect("open");
    assert_eq!(dialog.invalid, Some(Field::PluginValue));
    assert_eq!(dialog.run, Run::Idle);
}
