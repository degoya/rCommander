//! Hostile answers of a content plugin (RC-120-42, fourth acceptance criterion), rule by rule.

use rc_plugin_api::content::{
    Answer, Field, FieldType, MAX_CHOICES, MAX_KEY_CHARS, MAX_TEXT_CHARS, MAX_UNITS, Value,
};

use super::{answers, datetime, fields, is_date, is_time};
use crate::{bindings::content_world::exports::rcommander::plugin::content as wit, codes};

fn raw_field(name: &str) -> wit::Field {
    wit::Field {
        name: name.to_owned(),
        type_: wit::FieldType::Integer,
        units: Vec::new(),
        choices: Vec::new(),
        descending: false,
    }
}

fn field(field_type: FieldType, choices: &[&str]) -> Field {
    Field {
        name: "x".to_owned(),
        field_type,
        units: Vec::new(),
        choices: choices.iter().map(|choice| (*choice).to_owned()).collect(),
        descending: false,
    }
}

/// The checked answer of one value for a field of `field_type`.
fn one(value: wit::Value, field_type: FieldType) -> Answer {
    let field = field(field_type, &["a", "b"]);
    answers(vec![wit::Answer::Value(value)], &[&field], false)
        .expect("one answer for one pair")
        .remove(0)
}

fn what(answer: &Answer) -> Option<&str> {
    let Answer::Failed(failure) = answer else {
        return None;
    };
    assert_eq!(failure.code(), Some(codes::PLUGIN_BAD_OUTPUT));
    failure.params.get("what").map(String::as_str)
}

fn many(count: usize) -> Vec<String> {
    (0..count).map(|index| format!("k{index}")).collect()
}

#[test]
fn a_key_is_short_plain_and_there_once() {
    assert!(fields(vec![raw_field("a_1"), raw_field("b")]).is_ok());
    assert!(fields(vec![raw_field(&"k".repeat(MAX_KEY_CHARS))]).is_ok());
    for name in [
        "",
        "Width",
        "with space",
        "a-b",
        "a.b",
        "breite\u{00e4}",
        "a\u{202e}",
        &"k".repeat(MAX_KEY_CHARS + 1),
    ] {
        assert!(fields(vec![raw_field(name)]).is_err(), "{name:?}");
    }
    let twice = fields(vec![raw_field("a"), raw_field("b"), raw_field("a")]);
    assert_eq!(
        twice.expect_err("twice").code(),
        Some(codes::PLUGIN_BAD_OUTPUT)
    );
}

#[test]
fn units_and_choices_are_held_to_the_same_rules() {
    let with = |units: Vec<String>, choices: Vec<String>| {
        fields(vec![wit::Field {
            units,
            choices,
            ..raw_field("a")
        }])
    };
    assert!(with(many(MAX_UNITS), many(MAX_CHOICES)).is_ok());
    assert!(with(many(MAX_UNITS + 1), Vec::new()).is_err());
    assert!(with(Vec::new(), many(MAX_CHOICES + 1)).is_err());
    assert!(with(vec!["px".to_owned(), "px".to_owned()], Vec::new()).is_err());
    assert!(with(Vec::new(), vec!["Portrait".to_owned()]).is_err());
}

#[test]
fn a_value_of_another_type_is_bad_data() {
    let types = [
        FieldType::Integer,
        FieldType::Float,
        FieldType::Date,
        FieldType::Time,
        FieldType::Datetime,
        FieldType::Choice,
        FieldType::Text,
    ];
    for field_type in types {
        let answer = one(wit::Value::Boolean(true), field_type);
        assert_eq!(what(&answer), Some("value_type"), "{field_type:?}");
    }
    let answer = one(wit::Value::Integer(1), FieldType::Boolean);
    assert_eq!(what(&answer), Some("value_type"));
}

#[test]
fn a_float_is_finite() {
    for value in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let answer = one(wit::Value::Float(value), FieldType::Float);
        assert_eq!(what(&answer), Some("value_float"));
    }
    assert_eq!(
        one(wit::Value::Float(-0.5), FieldType::Float),
        Answer::Value(Value::Float(-0.5))
    );
}

#[test]
fn a_choice_is_one_the_field_has() {
    assert_eq!(
        one(wit::Value::Choice(1), FieldType::Choice),
        Answer::Value(Value::Choice(1))
    );
    for index in [2, u32::MAX] {
        let answer = one(wit::Value::Choice(index), FieldType::Choice);
        assert_eq!(what(&answer), Some("value_choice"));
    }
}

#[test]
fn a_text_is_cut_and_spelled_out() {
    let huge = "x".repeat(4 * 1024 * 1024);
    let Answer::Value(Value::Text(text)) = one(wit::Value::Text(huge), FieldType::Text) else {
        panic!("a text stays one");
    };
    assert_eq!(text.chars().count(), MAX_TEXT_CHARS + 1);
    assert!(text.ends_with('\u{2026}'));
    let Answer::Value(Value::Text(text)) = one(
        wit::Value::Text("a\tb\u{0}\u{202e}c".to_owned()),
        FieldType::Text,
    ) else {
        panic!("a text stays one");
    };
    assert_eq!(text, "a\\tb\\u{0}\\u{202e}c");
}

#[test]
fn a_date_is_a_day_of_the_calendar_from_1601_to_9999() {
    for date in [
        "2025-11-19",
        "1601-01-01",
        "9999-12-31",
        "2024-02-29",
        "2000-02-29",
    ] {
        assert!(is_date(date), "{date}");
    }
    for date in [
        "",
        "1600-12-31",
        "0000-01-01",
        "10000-01-01",
        "2025-13-01",
        "2025-00-10",
        "2025-02-29",
        "1900-02-29",
        "2025-04-31",
        "2025-01-00",
        "2025-1-1",
        "2025-11-19 ",
        "+025-11-19",
        "2025-11-19-1",
        "19.11.2025",
    ] {
        assert!(!is_date(date), "{date:?}");
        let answer = one(wit::Value::Date(date.to_owned()), FieldType::Date);
        assert_eq!(what(&answer), Some("value_date"));
    }
}

#[test]
fn a_time_is_one_of_the_day() {
    for time in ["00:00:00", "23:59:59"] {
        assert!(is_time(time), "{time}");
    }
    for time in [
        "24:00:00",
        "10:60:00",
        "10:00:60",
        "10:00",
        "10:00:00.5",
        "1:2:3",
        "",
    ] {
        assert!(!is_time(time), "{time:?}");
        let answer = one(wit::Value::Time(time.to_owned()), FieldType::Time);
        assert_eq!(what(&answer), Some("value_time"));
    }
}

#[test]
fn a_datetime_is_rfc_3339_in_utc() {
    let plain = "2025-11-19T10:00:00+00:00";
    assert_eq!(datetime(plain).as_deref(), Some(plain));
    assert_eq!(datetime("2025-11-19T10:00:00Z").as_deref(), Some(plain));
    assert_eq!(
        datetime("2025-11-19T10:00:00.25Z").as_deref(),
        Some("2025-11-19T10:00:00.25+00:00")
    );
    for text in [
        "",
        "Z",
        "2025-11-19",
        "2025-11-19T10:00:00",
        "2025-11-19 10:00:00Z",
        "2025-11-19T10:00:00+01:00",
        "2025-11-19T10:00:00.Z",
        "2025-11-19T10:00:00.1234567890Z",
        "1500-11-19T10:00:00Z",
        "2025-11-19T25:00:00Z",
    ] {
        assert_eq!(datetime(text), None, "{text:?}");
    }
}
