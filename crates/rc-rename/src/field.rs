//! `[=prefix.field.unit]`: a content plugin's field in a mask (RC-130-02).
//!
//! The crate reads no file: whoever plans asks [`fields_of`] which fields the masks name, reads
//! them and hands the texts in as [`FieldValues`]. A value is text from a stranger's file, so
//! [`FieldValue::of`] takes it apart before a mask sees it: what separates folders or is refused
//! in a name becomes `_`, what shows as nothing or turns the reading direction goes, and it is
//! bounded. The whole new name is checked afterwards like any other ([`crate::check_path`]).

use std::collections::HashMap;

use crate::args::range;
use crate::chars::invisible;
use crate::error::{MaskField, PatternError, PatternErrorKind, RenameError};
use crate::pattern::{Pattern, Token, parse};
use crate::rule::RenameRule;

/// The most characters of a value a new name gets: no name holds more.
pub const MAX_FIELD_CHARS: usize = 255;

/// The longest prefix, field or unit, as the plugin contract has its keys.
const MAX_PART_CHARS: usize = 32;

/// What one entry has for one field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FieldValue {
    /// The value, fit for a name; never empty.
    Text(String),
    /// The entry has none, or nobody may read it.
    Missing,
    /// Not read yet.
    Pending,
}

impl FieldValue {
    /// `text` from a file as a name may hold it; [`FieldValue::Missing`] when nothing is left.
    #[must_use]
    pub fn of(text: &str) -> Self {
        let shown = without_spelled_out(text);
        let kept: String = shown
            .chars()
            .filter(|c| !invisible(*c))
            .map(|c| match c {
                '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
                // A line or paragraph separator is no control character, yet breaks a line.
                '\u{2028}' | '\u{2029}' => ' ',
                c => c,
            })
            .collect();
        let bounded: String = kept.trim().chars().take(MAX_FIELD_CHARS).collect();
        let bounded = bounded.trim_end();
        if bounded.is_empty() {
            Self::Missing
        } else {
            Self::Text(bounded.to_owned())
        }
    }
}

/// `text` without the invisible characters the plugin host spelled out (`\u{202e}`): in a name
/// they go, as they would unspelled.
fn without_spelled_out(text: &str) -> String {
    const OPEN: &str = "\\u{";
    let mut kept = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(OPEN) {
        let after = &rest[at + OPEN.len()..];
        let spelled = after.split_once('}').filter(|(hex, _)| {
            u32::from_str_radix(hex, 16)
                .ok()
                .and_then(char::from_u32)
                .is_some_and(invisible)
        });
        match spelled {
            Some((_, behind)) => {
                kept.push_str(&rest[..at]);
                rest = behind;
            }
            None => {
                kept.push_str(&rest[..at + OPEN.len()]);
                rest = after;
            }
        }
    }
    kept.push_str(rest);
    kept
}

/// The values of the masks' fields, one row per entry of the plan in its order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FieldValues {
    /// Where each known field's value stands in a row.
    columns: HashMap<String, usize>,
    rows: Vec<Vec<FieldValue>>,
}

impl FieldValues {
    /// The fields that exist, as [`fields_of`] names them, for `entries` entries: every value
    /// still [`FieldValue::Pending`]. A field of the masks that is not among them is an error of
    /// the plan.
    #[must_use]
    pub fn pending(fields: &[String], entries: usize) -> Self {
        Self {
            columns: fields.iter().cloned().zip(0..).collect(),
            rows: vec![vec![FieldValue::Pending; fields.len()]; entries],
        }
    }

    /// The value of field number `field` of entry number `entry`; nothing beyond the table.
    pub fn set(&mut self, entry: usize, field: usize, value: FieldValue) {
        if let Some(slot) = self.rows.get_mut(entry).and_then(|row| row.get_mut(field)) {
            *slot = value;
        }
    }

    /// The value the mask's field `name` has for the entry at `entry`.
    pub(crate) fn get(&self, entry: usize, name: &str) -> &FieldValue {
        self.columns
            .get(name)
            .and_then(|column| self.rows.get(entry)?.get(*column))
            .unwrap_or(&FieldValue::Missing)
    }

    /// Refuses a mask with a field that is not known here.
    pub(crate) fn check(&self, mask: MaskField, pattern: &Pattern) -> Result<(), RenameError> {
        for token in pattern.tokens() {
            if let Token::Field { name, position, .. } = token
                && !self.columns.contains_key(name)
            {
                return Err(RenameError::Mask {
                    field: mask,
                    error: PatternError {
                        position: *position,
                        kind: PatternErrorKind::UnknownField { text: name.clone() },
                    },
                });
            }
        }
        Ok(())
    }
}

/// The fields `rule`'s masks name, `prefix.field` or `prefix.field.unit`, each once; none while a
/// name list stands in for the masks, and none of a mask that does not parse: the plan says why.
#[must_use]
pub fn fields_of(rule: &RenameRule) -> Vec<String> {
    let mut fields: Vec<String> = Vec::new();
    if rule.names.is_some() || rule.check().is_err() {
        return fields;
    }
    for mask in [&rule.name_mask, &rule.extension_mask] {
        let Ok(pattern) = parse(mask) else {
            return Vec::new();
        };
        for token in pattern.tokens() {
            if let Token::Field { name, .. } = token
                && !fields.contains(name)
            {
                fields.push(name.clone());
            }
        }
    }
    fields
}

/// The token for `body`, what follows `[=`: the field and, after a `:`, the characters of its
/// value as `[N]` takes them. `None` when it is not written so.
pub(crate) fn field(body: &str, position: usize) -> Option<Token> {
    let (name, range) = match body.split_once(':') {
        Some((_, "")) => return None,
        Some((name, characters)) => (name, range(characters)?),
        None => (body, range("")?),
    };
    let parts: Vec<&str> = name.split('.').collect();
    let key = |part: &&str| {
        (1..=MAX_PART_CHARS).contains(&part.len())
            && part
                .bytes()
                .all(|byte| matches!(byte, b'a'..=b'z' | b'0'..=b'9' | b'_'))
    };
    (matches!(parts.len(), 2 | 3) && parts.iter().all(key)).then(|| Token::Field {
        name: name.to_owned(),
        range,
        position,
    })
}

#[cfg(test)]
#[path = "field_tests.rs"]
mod tests;
