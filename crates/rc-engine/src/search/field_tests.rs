//! The condition read against the plugins' fields, and the typed values compared.

use std::collections::BTreeMap;

use rc_plugin_api::content::Field;
use rc_plugin_host::MatchSection;

use super::*;
use crate::search::SearchQuery;

const ID: &str = "0193d3a0-1111-7abc-8def-0123456789ab";
const OTHER_ID: &str = "0193d3a0-2222-7abc-8def-0123456789ab";

/// A plugin with the prefix `t` and one field per type, named after it; `integer` has units.
fn plugin(id: &str) -> ContentPluginInfo {
    let field = |name: &str, field_type, units: &[&str], choices: &[&str]| Field {
        name: name.to_owned(),
        field_type,
        units: units.iter().map(|unit| (*unit).to_owned()).collect(),
        choices: choices.iter().map(|choice| (*choice).to_owned()).collect(),
        descending: false,
    };
    let fields = [
        field("integer", FieldType::Integer, &["px", "cm"], &[]),
        field("float", FieldType::Float, &[], &[]),
        field("date", FieldType::Date, &[], &[]),
        field("time", FieldType::Time, &[], &[]),
        field("datetime", FieldType::Datetime, &[], &[]),
        field("boolean", FieldType::Boolean, &[], &[]),
        field("choice", FieldType::Choice, &[], &["grey", "colour"]),
        field("text", FieldType::Text, &[], &[]),
    ];
    let texts = BTreeMap::from([("choice.colour".to_owned(), "In colour".to_owned())]);
    ContentPluginInfo::new((id, "T", "1.0.0"), MatchSection::default(), &fields, &texts)
        .with_prefix("t")
}

fn catalogue() -> ContentCatalogue {
    ContentCatalogue {
        plugins: vec![plugin(ID)],
    }
}

fn resolved(
    field: &str,
    compare: FieldCompare,
    value: &str,
) -> Result<FieldMatcher, SearchFieldError> {
    FieldQuery {
        field: field.to_owned(),
        compare,
        value: value.to_owned(),
    }
    .resolve(&catalogue())
}

/// Whether a file with `value` passes `field compare wanted`.
fn passes(field: &str, compare: FieldCompare, wanted: &str, value: &ContentValue) -> bool {
    resolved(field, compare, wanted)
        .expect("a condition")
        .matches(value)
}

/// Which of the six orders `value` passes against `wanted`.
fn orders(field: &str, wanted: &str, value: &ContentValue) -> Vec<&'static str> {
    FieldCompare::fitting(FieldType::Integer)
        .iter()
        .filter(|compare| passes(field, **compare, wanted, value))
        .map(|compare| compare.as_str())
        .collect()
}

const LESS: [&str; 3] = ["!=", "<", "<="];
const EQUAL: [&str; 3] = ["=", "<=", ">="];
const GREATER: [&str; 3] = ["!=", ">", ">="];

#[test]
fn numbers_compare_as_numbers() {
    let integer = |wanted, value| orders("t.integer.px", wanted, &ContentValue::Integer(value));
    assert_eq!(integer("1920", 640), LESS);
    assert_eq!(integer(" 1920 ", 1920), EQUAL);
    assert_eq!(integer("9", 10), GREATER, "not as texts");
    assert_eq!(integer("-3", -4), LESS);
    let float = |wanted, value| orders("t.float", wanted, &ContentValue::Float(value));
    assert_eq!(float("2.5", 2.25), LESS);
    assert_eq!(float("2.5", 2.5), EQUAL);
    assert_eq!(float("2", 2.5), GREATER);
}

#[test]
fn days_and_times_compare_in_their_order() {
    let date = |value: &str| {
        let value = ContentValue::Date(value.to_owned());
        orders("t.date", "2025-11-19", &value)
    };
    assert_eq!(date("2025-02-20"), LESS);
    assert_eq!(date("2025-11-19"), EQUAL);
    assert_eq!(date("2026-01-01"), GREATER);
    let time =
        |wanted: &str, value: &str| orders("t.time", wanted, &ContentValue::Time(value.to_owned()));
    assert_eq!(time("10:00", "09:59:59"), LESS);
    assert_eq!(time("10:00", "10:00:00"), EQUAL);
    assert_eq!(time("10:00:30", "10:00:31"), GREATER);
}

/// A date with a time is as exact as it was written: a second, a minute, or a whole day.
#[test]
fn an_instant_is_as_exact_as_it_was_written() {
    let at = |wanted: &str, value: &str| {
        let value = ContentValue::Datetime(value.to_owned());
        orders("t.datetime", wanted, &value)
    };
    let written = "2025-11-19T10:00:00Z";
    assert_eq!(at(written, "2025-11-19T09:59:59+00:00"), LESS);
    assert_eq!(at(written, "2025-11-19T10:00:00.5+00:00"), EQUAL);
    assert_eq!(at(written, "2025-11-19T10:00:01+00:00"), GREATER);
    assert_eq!(
        at("2025-11-19T12:00:00+02:00", "2025-11-19T10:00:00+00:00"),
        EQUAL
    );

    // Local time, whatever the machine's zone is.
    let utc = |day: Date, (hour, minute, second)| {
        TimeZone::system()
            .to_ambiguous_timestamp(day.at(hour, minute, second, 0))
            .compatible()
            .expect("a time")
            .to_string()
    };
    let day = Date::strptime("%Y-%m-%d", "2025-11-19").expect("a day");
    let next = day.tomorrow().expect("a day");
    assert_eq!(at("2025-11-19", &utc(day, (0, 0, 0))), EQUAL);
    assert_eq!(at("2025-11-19", &utc(day, (23, 59, 59))), EQUAL);
    assert_eq!(at("2025-11-19", &utc(next, (0, 0, 0))), GREATER);
    assert_eq!(at("2025-11-19 10:15", &utc(day, (10, 15, 59))), EQUAL);
    assert_eq!(at("2025-11-19 10:15", &utc(day, (10, 14, 59))), LESS);
    assert_eq!(at("2025-11-19 10:15:30", &utc(day, (10, 15, 31))), GREATER);
    assert_eq!(at("2025-11-19T10:15:30", &utc(day, (10, 15, 30))), EQUAL);
}

#[test]
fn switches_and_choices_are_equal_or_not() {
    use FieldCompare::{Equal, NotEqual};
    let yes = ContentValue::Boolean(true);
    assert!(passes("t.boolean", Equal, "True", &yes));
    assert!(!passes("t.boolean", NotEqual, "true", &yes));
    assert!(passes("t.boolean", NotEqual, "false", &yes));
    let colour = ContentValue::Choice(1);
    assert!(passes("t.choice", Equal, "colour", &colour), "by its key");
    assert!(
        passes("t.choice", Equal, "in COLOUR", &colour),
        "by its name"
    );
    assert!(passes("t.choice", NotEqual, "grey", &colour));
}

#[test]
fn texts_compare_without_case() {
    use FieldCompare::{Contains, Equal, NotEqual};
    let author = ContentValue::Text("Ada Lovelace".to_owned());
    assert!(passes("t.text", Equal, "ada lovelace", &author));
    assert!(!passes("t.text", Equal, "ada", &author));
    assert!(passes("t.text", NotEqual, "ada", &author));
    assert!(passes("t.text", Contains, "LOVE", &author));
    assert!(!passes("t.text", Contains, "hate", &author));
}

#[test]
fn a_value_of_another_type_never_passes() {
    let text = ContentValue::Text("7".to_owned());
    assert_eq!(orders("t.integer", "7", &text), Vec::<&str>::new());
}

#[test]
fn a_value_that_does_not_read_is_refused() {
    let cases: [(&str, &[&str]); 8] = [
        ("t.integer", &["", "wide", "1.5", "9223372036854775808"]),
        ("t.float", &["", "1,5", "nan", "inf", "x"]),
        ("t.date", &["19.11.2025", "2025-02-30", "2025-11"]),
        ("t.time", &["25:00", "noon", "10"]),
        ("t.datetime", &["yesterday", "2025-11-19 25:00", "10:00"]),
        ("t.boolean", &["", "maybe"]),
        ("t.choice", &["", "red", "1"]),
        ("t.text", &["", "  "]),
    ];
    for (field, values) in cases {
        for value in values {
            let error = resolved(field, FieldCompare::Equal, value).expect_err(value);
            assert_eq!(error.code(), "search_field_value", "{field} {value:?}");
        }
    }
}

#[test]
fn a_comparison_the_type_has_no_order_for_is_refused() {
    for (field, compare, value) in [
        ("t.integer", FieldCompare::Contains, "1"),
        ("t.text", FieldCompare::Less, "a"),
        ("t.boolean", FieldCompare::GreaterOrEqual, "true"),
        ("t.choice", FieldCompare::Contains, "grey"),
    ] {
        let error = resolved(field, compare, value).expect_err("refused");
        assert_eq!(error.code(), "search_field_compare", "{field}");
    }
}

/// A condition on a plugin that is off or gone, a field it does not have or a prefix two plugins
/// share is refused, and the refusal names what there is.
#[test]
fn a_field_that_is_not_on_offer_is_refused() {
    for field in ["", "t", "t.depth", "t.integer.mm", "gone.integer"] {
        let error = resolved(field, FieldCompare::Equal, "1").expect_err(field);
        assert_eq!(error.code(), "search_field_unknown", "{field}");
        assert!(error.to_string().contains("t.integer.px"), "{error}");
    }
    let query = FieldQuery {
        field: "t.integer".to_owned(),
        compare: FieldCompare::Equal,
        value: "1".to_owned(),
    };
    let none = query.resolve(&ContentCatalogue::default());
    assert!(none.expect_err("none").to_string().ends_with("none"));
    let twice = ContentCatalogue {
        plugins: vec![plugin(ID), plugin(OTHER_ID)],
    };
    assert_eq!(offered_fields(&twice).count(), 0);
    assert!(query.resolve(&twice).is_err());
}

#[test]
fn every_unit_is_a_field_of_its_own() {
    let catalogue = catalogue();
    let names: Vec<String> = offered_fields(&catalogue)
        .map(|offered| offered.name)
        .collect();
    assert_eq!(names[..3], ["t.integer.px", "t.integer.cm", "t.float"]);
    assert_eq!(names.len(), 9);
}

/// A search written before there was a condition reads as it was, and one with a condition keeps
/// its comparison as people write it.
#[test]
fn a_search_without_the_condition_reads_unchanged() {
    let old: SearchQuery =
        serde_json::from_str(r#"{ "name": "*.png", "filters": { "min_size": 10 } }"#)
            .expect("reads");
    assert_eq!(old.field, None);
    assert_eq!(old.filters.min_size, Some(10));
    let text = r#"{ "field": { "field": "image.width.px", "compare": ">=", "value": "1920" } }"#;
    let new: SearchQuery = serde_json::from_str(text).expect("reads");
    let field = new.field.expect("a condition");
    assert_eq!(field.compare, FieldCompare::GreaterOrEqual);
    let written = serde_json::to_value(&field).expect("writes");
    assert_eq!(written["compare"], ">=");
    for compare in FieldCompare::fitting(FieldType::Integer)
        .iter()
        .chain(FieldCompare::fitting(FieldType::Text))
    {
        let written = serde_json::to_value(compare).expect("writes");
        assert_eq!(written, compare.as_str());
    }
}
