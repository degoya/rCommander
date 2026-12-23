//! What a content plugin answers, held to the host's rules (RC-120-42; `docs/plugins.md`,
//! "Content (WDX)"): the field list as a whole - one broken key and no field is offered, since a
//! field is addressed by its place in the list -, the answers one by one, so a broken value
//! empties its own cell and no other.

use rc_plugin_api::content::{
    Answer, Field, FieldType, MAX_CHOICES, MAX_FIELDS, MAX_KEY_CHARS, MAX_TEXT_CHARS, MAX_UNITS,
    Value,
};
use rc_plugin_types::Failure;

use crate::{
    bindings::content_world::exports::rcommander::plugin::content as wit,
    failure::{self, readable},
    viewer::from_wit_failure,
};

/// The years a date may name, as every time a plugin hands over (Windows' file times).
const YEARS: std::ops::RangeInclusive<u32> = 1601..=9999;
/// The most digits of a second's fraction: nanoseconds.
const MAX_FRACTION_DIGITS: usize = 9;

/// The fields `fields` announced.
pub(super) fn fields(raw: Vec<wit::Field>) -> Result<Vec<Field>, Failure> {
    if raw.len() > MAX_FIELDS {
        return Err(failure::bad_output("field_count"));
    }
    if !distinct_keys(raw.iter().map(|field| field.name.as_str())) {
        return Err(failure::bad_output("field_name"));
    }
    raw.into_iter().map(field).collect()
}

fn field(raw: wit::Field) -> Result<Field, Failure> {
    if raw.units.len() > MAX_UNITS || !distinct_keys(raw.units.iter().map(String::as_str)) {
        return Err(failure::bad_output("field_units"));
    }
    if raw.choices.len() > MAX_CHOICES || !distinct_keys(raw.choices.iter().map(String::as_str)) {
        return Err(failure::bad_output("field_choices"));
    }
    Ok(Field {
        name: raw.name,
        field_type: match raw.type_ {
            wit::FieldType::Integer => FieldType::Integer,
            wit::FieldType::Float => FieldType::Float,
            wit::FieldType::Date => FieldType::Date,
            wit::FieldType::Time => FieldType::Time,
            wit::FieldType::Datetime => FieldType::Datetime,
            wit::FieldType::Boolean => FieldType::Boolean,
            wit::FieldType::Choice => FieldType::Choice,
            wit::FieldType::Text => FieldType::Text,
        },
        units: raw.units,
        choices: raw.choices,
        descending: raw.descending,
    })
}

/// Whether every key is `a-z0-9_`, 1 to [`MAX_KEY_CHARS`] characters, and there once.
fn distinct_keys<'a>(keys: impl Iterator<Item = &'a str>) -> bool {
    let mut seen = std::collections::BTreeSet::new();
    for key in keys {
        let plain = (1..=MAX_KEY_CHARS).contains(&key.len())
            && key
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_');
        if !plain || !seen.insert(key) {
            return false;
        }
    }
    true
}

/// The answers of one `get`, `asked` the field of each wanted pair.
pub(super) fn answers(
    raw: Vec<wit::Answer>,
    asked: &[&Field],
    slow_allowed: bool,
) -> Result<Vec<Answer>, Failure> {
    if raw.len() != asked.len() {
        return Err(failure::bad_output("answer_count"));
    }
    Ok(raw
        .into_iter()
        .zip(asked)
        .map(|(raw, field)| match raw {
            wit::Answer::Value(raw) => value(raw, field).map_or_else(
                |what| Answer::Failed(failure::bad_output(what)),
                Answer::Value,
            ),
            wit::Answer::Empty => Answer::Empty,
            // Slow was allowed: asked again, it would answer the same for ever.
            wit::Answer::Delayed if slow_allowed => {
                Answer::Failed(failure::bad_output("still_delayed"))
            }
            wit::Answer::Delayed => Answer::Delayed,
            wit::Answer::Failed(failed) => Answer::Failed(from_wit_failure(failed)),
        })
        .collect())
}

/// One value of `field`, or which rule it broke.
fn value(raw: wit::Value, field: &Field) -> Result<Value, &'static str> {
    match (raw, field.field_type) {
        (wit::Value::Integer(value), FieldType::Integer) => Ok(Value::Integer(value)),
        (wit::Value::Float(value), FieldType::Float) => {
            if value.is_finite() {
                Ok(Value::Float(value))
            } else {
                Err("value_float")
            }
        }
        (wit::Value::Date(text), FieldType::Date) => {
            if is_date(&text) {
                Ok(Value::Date(text))
            } else {
                Err("value_date")
            }
        }
        (wit::Value::Time(text), FieldType::Time) => {
            if is_time(&text) {
                Ok(Value::Time(text))
            } else {
                Err("value_time")
            }
        }
        (wit::Value::Datetime(text), FieldType::Datetime) => {
            datetime(&text).map(Value::Datetime).ok_or("value_datetime")
        }
        (wit::Value::Boolean(value), FieldType::Boolean) => Ok(Value::Boolean(value)),
        (wit::Value::Choice(index), FieldType::Choice) => {
            if usize::try_from(index).is_ok_and(|index| index < field.choices.len()) {
                Ok(Value::Choice(index))
            } else {
                Err("value_choice")
            }
        }
        (wit::Value::Text(text), FieldType::Text) => {
            Ok(Value::Text(readable(&text, MAX_TEXT_CHARS)))
        }
        _ => Err("value_type"),
    }
}

/// `count` ASCII digits as a number; no sign, no blank.
fn digits(text: &str, count: usize) -> Option<u32> {
    (text.len() == count && text.bytes().all(|byte| byte.is_ascii_digit()))
        .then(|| text.parse().ok())
        .flatten()
}

/// `2025-11-19`, a day the calendar has.
fn is_date(text: &str) -> bool {
    let mut parts = text.splitn(3, '-');
    let mut next = |count| parts.next().and_then(|part| digits(part, count));
    let (Some(year), Some(month), Some(day)) = (next(4), next(2), next(2)) else {
        return false;
    };
    let leap = year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return false,
    };
    YEARS.contains(&year) && (1..=days).contains(&day)
}

/// `10:00:00`.
fn is_time(text: &str) -> bool {
    let mut parts = text.splitn(3, ':');
    let mut next = || parts.next().and_then(|part| digits(part, 2));
    matches!(
        (next(), next(), next()),
        (Some(hour), Some(minute), Some(second)) if hour < 24 && minute < 60 && second < 60
    )
}

/// An RFC 3339 time in UTC as `source-info.modified` writes one: `2025-11-19T10:00:00+00:00`, a
/// fraction of a second allowed. `Z` becomes the numeric offset; another offset is refused, so
/// two times always compare as they stand.
pub(crate) fn datetime(text: &str) -> Option<String> {
    let local = text
        .strip_suffix("+00:00")
        .or_else(|| text.strip_suffix('Z'))?;
    let (date, time) = local.split_once('T')?;
    let (clock, fraction) = match time.split_once('.') {
        Some((clock, fraction)) => (clock, Some(fraction)),
        None => (time, None),
    };
    let whole = fraction.is_none_or(|fraction| {
        (1..=MAX_FRACTION_DIGITS).contains(&fraction.len())
            && fraction.bytes().all(|byte| byte.is_ascii_digit())
    });
    (is_date(date) && is_time(clock) && whole).then(|| format!("{local}+00:00"))
}

#[cfg(test)]
#[path = "validate_tests.rs"]
mod tests;
