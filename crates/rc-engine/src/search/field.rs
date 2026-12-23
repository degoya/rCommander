//! A condition on a content plugin's field (RC-130-01): `image.width.px >= 1920`.
//!
//! The field is named as [`ContentCatalogue::named`] reads it, the value is text. Both are checked
//! before the search starts ([`FieldQuery::resolve`]): a field no enabled plugin offers, a
//! comparison that does not fit the field's type and a value that does not read as one are
//! refused, each with its code. The typed values are compared here, never by the plugin.
//!
//! [`FieldCheck`] (`check.rs`) asks the files.

mod check;

use std::{cmp::Ordering, fmt};

use jiff::{
    Timestamp,
    civil::{Date, DateTime, Time},
    tz::TimeZone,
};
use serde::{Deserialize, Serialize};

pub(crate) use self::check::FieldCheck;
pub(super) use self::check::Verdict;
use crate::{
    EngineError,
    columns::{
        ContentCatalogue, ContentFieldInfo, ContentLabel, ContentPluginInfo, ContentValue,
        FieldType, PluginField,
    },
};

/// Fields an error names at most.
const MAX_NAMED: usize = 20;

/// How a file's value is compared with the one asked for.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FieldCompare {
    #[default]
    #[serde(rename = "=")]
    Equal,
    #[serde(rename = "!=")]
    NotEqual,
    #[serde(rename = "<")]
    Less,
    #[serde(rename = "<=")]
    LessOrEqual,
    #[serde(rename = ">")]
    Greater,
    #[serde(rename = ">=")]
    GreaterOrEqual,
    /// Texts only.
    #[serde(rename = "contains")]
    Contains,
}

impl FieldCompare {
    /// The comparisons a field of `kind` takes.
    #[must_use]
    pub fn fitting(kind: FieldType) -> &'static [Self] {
        match kind {
            FieldType::Integer
            | FieldType::Float
            | FieldType::Date
            | FieldType::Time
            | FieldType::Datetime => &[
                Self::Equal,
                Self::NotEqual,
                Self::Less,
                Self::LessOrEqual,
                Self::Greater,
                Self::GreaterOrEqual,
            ],
            FieldType::Text => &[Self::Equal, Self::NotEqual, Self::Contains],
            FieldType::Boolean | FieldType::Choice => &[Self::Equal, Self::NotEqual],
        }
    }

    /// As it is written: `>=`, `contains`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Equal => "=",
            Self::NotEqual => "!=",
            Self::Less => "<",
            Self::LessOrEqual => "<=",
            Self::Greater => ">",
            Self::GreaterOrEqual => ">=",
            Self::Contains => "contains",
        }
    }

    /// Whether a value that is `order` to the one asked for passes.
    fn holds(self, order: Ordering) -> bool {
        match self {
            Self::Equal => order.is_eq(),
            Self::NotEqual => order.is_ne(),
            Self::Less => order.is_lt(),
            Self::LessOrEqual => order.is_le(),
            Self::Greater => order.is_gt(),
            Self::GreaterOrEqual => order.is_ge(),
            // Decided on the texts themselves.
            Self::Contains => false,
        }
    }
}

impl fmt::Display for FieldCompare {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// The condition as a search carries it.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct FieldQuery {
    /// `<prefix>.<field>` or `<prefix>.<field>.<unit>`; without its unit a field is in its first.
    pub field: String,
    #[serde(default)]
    pub compare: FieldCompare,
    /// Read as the field's type: a whole number, a number with a decimal point, `YYYY-MM-DD`,
    /// `HH:MM[:SS]`, for a date with a time either of them together (local time), a day alone or
    /// RFC 3339, `true` or `false`, a choice by its key or its name, or a text (case does not
    /// count).
    pub value: String,
}

/// Why a [`FieldQuery`] is refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum SearchFieldError {
    #[error("no enabled content plugin has the field {field:?}; on offer: {offered}")]
    Unknown { field: String, offered: String },
    #[error("the field takes {fitting}, not {compare}")]
    Compare {
        compare: FieldCompare,
        fitting: String,
    },
    #[error("the value is not {expected}")]
    Value { expected: &'static str },
}

impl SearchFieldError {
    /// Every code of these refusals.
    pub const ALL_CODES: &[&str] = &[
        "search_field_unknown",
        "search_field_compare",
        "search_field_value",
    ];

    /// The stable code.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::Unknown { .. } => "search_field_unknown",
            Self::Compare { .. } => "search_field_compare",
            Self::Value { .. } => "search_field_value",
        }
    }
}

impl From<SearchFieldError> for EngineError {
    fn from(error: SearchFieldError) -> Self {
        Self::SearchField(error)
    }
}

/// A field a search can ask for, in one of its units.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OfferedField<'a> {
    /// What [`FieldQuery::field`] calls it.
    pub name: String,
    pub plugin: &'a ContentPluginInfo,
    pub field: &'a ContentFieldInfo,
    pub unit: Option<&'a ContentLabel>,
}

/// The fields of `catalogue` a search can name, one per unit, in the plugins' order.
pub fn offered_fields(catalogue: &ContentCatalogue) -> impl Iterator<Item = OfferedField<'_>> {
    catalogue.plugins.iter().flat_map(move |plugin| {
        plugin.fields.iter().flat_map(move |field| {
            let units: Vec<Option<&ContentLabel>> = if field.units.is_empty() {
                vec![None]
            } else {
                field.units.iter().map(Some).collect()
            };
            units.into_iter().filter_map(move |unit| {
                let key = unit.map(|unit| unit.key.as_str());
                let named = PluginField::new(&plugin.id, &field.key, key).ok()?;
                let name = catalogue.name_of(&named)?;
                // Not where two plugins share a prefix: the name would be a guess.
                (catalogue.named(&name) == Some(named)).then_some(OfferedField {
                    name,
                    plugin,
                    field,
                    unit,
                })
            })
        })
    })
}

impl FieldQuery {
    /// The condition against the plugins of `catalogue`.
    pub(crate) fn resolve(
        &self,
        catalogue: &ContentCatalogue,
    ) -> Result<FieldMatcher, SearchFieldError> {
        let unknown = || SearchFieldError::Unknown {
            field: self.field.clone(),
            offered: listed(catalogue),
        };
        let field = catalogue.named(self.field.trim()).ok_or_else(unknown)?;
        let (info, _) = catalogue.find(&field).ok_or_else(unknown)?;
        let fitting = FieldCompare::fitting(info.kind);
        if !fitting.contains(&self.compare) {
            let fitting: Vec<&str> = fitting.iter().map(|compare| compare.as_str()).collect();
            return Err(SearchFieldError::Compare {
                compare: self.compare,
                fitting: fitting.join(" "),
            });
        }
        let wanted = Wanted::read(&self.value, info).ok_or(SearchFieldError::Value {
            expected: expected(info.kind),
        })?;
        Ok(FieldMatcher {
            field,
            compare: self.compare,
            wanted,
        })
    }
}

/// The names on offer, the first [`MAX_NAMED`].
fn listed(catalogue: &ContentCatalogue) -> String {
    let mut names: Vec<String> = offered_fields(catalogue)
        .take(MAX_NAMED + 1)
        .map(|offered| offered.name)
        .collect();
    if names.is_empty() {
        return "none".to_owned();
    }
    if names.len() > MAX_NAMED {
        names.truncate(MAX_NAMED);
        names.push("...".to_owned());
    }
    names.join(", ")
}

fn expected(kind: FieldType) -> &'static str {
    match kind {
        FieldType::Integer => "a whole number",
        FieldType::Float => "a number (with a decimal point)",
        FieldType::Date => "a date (YYYY-MM-DD)",
        FieldType::Time => "a time (HH:MM or HH:MM:SS)",
        FieldType::Datetime => "a date, or a date and time (YYYY-MM-DD HH:MM:SS, or RFC 3339)",
        FieldType::Boolean => "true or false",
        FieldType::Choice => "one of the field's choices",
        FieldType::Text => "a text of at least one character",
    }
}

/// The value asked for, in the field's type.
#[derive(Debug, Clone, PartialEq)]
enum Wanted {
    Integer(i64),
    /// Finite.
    Float(f64),
    /// `2025-11-19`, as a plugin's dates are written: they compare as texts.
    Date(String),
    /// `10:00:00`, as a plugin's times are.
    Time(String),
    /// The Unix seconds from the first to before the second: a day, a minute or a second, as
    /// exact as it was written.
    Instant(i64, i64),
    Boolean(bool),
    Choice(u32),
    /// In lower case.
    Text(String),
}

impl Wanted {
    /// `text` as a value of `info`; `None` when it is none.
    fn read(text: &str, info: &ContentFieldInfo) -> Option<Self> {
        let word = text.trim();
        if word.is_empty() {
            return None;
        }
        match info.kind {
            FieldType::Integer => word.parse().ok().map(Self::Integer),
            FieldType::Float => word
                .parse()
                .ok()
                .filter(|number: &f64| number.is_finite())
                .map(Self::Float),
            FieldType::Date => Date::strptime("%Y-%m-%d", word)
                .ok()
                .map(|day| Self::Date(day.to_string())),
            FieldType::Time => ["%H:%M:%S", "%H:%M"]
                .into_iter()
                .find_map(|format| Time::strptime(format, word).ok())
                .map(|time| Self::Time(time.to_string())),
            FieldType::Datetime => instant(word),
            FieldType::Boolean => match word.to_ascii_lowercase().as_str() {
                "true" => Some(Self::Boolean(true)),
                "false" => Some(Self::Boolean(false)),
                _ => None,
            },
            FieldType::Choice => choice(word, &info.choices).map(Self::Choice),
            FieldType::Text => Some(Self::Text(text.to_lowercase())),
        }
    }
}

/// A day, a minute or a second of local time, or a second written as RFC 3339.
fn instant(text: &str) -> Option<Wanted> {
    if let Ok(at) = text.parse::<Timestamp>() {
        return Some(Wanted::Instant(at.as_second(), at.as_second() + 1));
    }
    let local = |time: DateTime| {
        TimeZone::system()
            .to_ambiguous_timestamp(time)
            .compatible()
            .ok()
            .map(Timestamp::as_second)
    };
    if let Ok(day) = Date::strptime("%Y-%m-%d", text) {
        let next = day.tomorrow().ok()?;
        return Some(Wanted::Instant(
            local(day.at(0, 0, 0, 0))?,
            local(next.at(0, 0, 0, 0))?,
        ));
    }
    let text = text.replacen('T', " ", 1);
    [("%Y-%m-%d %H:%M:%S", 1), ("%Y-%m-%d %H:%M", 60)]
        .into_iter()
        .find_map(|(format, seconds)| {
            let from = local(DateTime::strptime(format, &text).ok()?)?;
            Some(Wanted::Instant(from, from + seconds))
        })
}

/// The index of the choice `word`: by its key, else by its name in the interface's language.
fn choice(word: &str, choices: &[ContentLabel]) -> Option<u32> {
    let folded = word.to_lowercase();
    choices
        .iter()
        .position(|choice| choice.key == word)
        .or_else(|| {
            choices
                .iter()
                .position(|choice| choice.label.to_lowercase() == folded)
        })
        .and_then(|at| u32::try_from(at).ok())
}

/// A [`FieldQuery`] ready to compare.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct FieldMatcher {
    field: PluginField,
    compare: FieldCompare,
    wanted: Wanted,
}

impl FieldMatcher {
    /// Whether a file whose field is `value` passes; one of another type never does.
    pub(crate) fn matches(&self, value: &ContentValue) -> bool {
        let order = match (&self.wanted, value) {
            (Wanted::Integer(wanted), ContentValue::Integer(value)) => Some(value.cmp(wanted)),
            (Wanted::Float(wanted), ContentValue::Float(value)) => value.partial_cmp(wanted),
            (Wanted::Date(wanted), ContentValue::Date(value))
            | (Wanted::Time(wanted), ContentValue::Time(value)) => Some(value.cmp(wanted)),
            (Wanted::Instant(from, until), ContentValue::Datetime(value)) => {
                value.parse::<Timestamp>().ok().map(|at| {
                    let at = at.as_second();
                    if at < *from {
                        Ordering::Less
                    } else if at >= *until {
                        Ordering::Greater
                    } else {
                        Ordering::Equal
                    }
                })
            }
            (Wanted::Boolean(wanted), ContentValue::Boolean(value)) => Some(value.cmp(wanted)),
            (Wanted::Choice(wanted), ContentValue::Choice(value)) => Some(value.cmp(wanted)),
            (Wanted::Text(wanted), ContentValue::Text(value)) => {
                let value = value.to_lowercase();
                if self.compare == FieldCompare::Contains {
                    return value.contains(wanted.as_str());
                }
                Some(value.cmp(wanted))
            }
            _ => None,
        };
        order.is_some_and(|order| self.compare.holds(order))
    }
}

#[cfg(test)]
#[path = "field_tests.rs"]
mod tests;
