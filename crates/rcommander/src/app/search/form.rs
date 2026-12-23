//! What the find-files dialog's fields hold, and the search they make: masks, start folders,
//! depth and text on the first tab, size, date, attributes and kind on the second, as Total
//! Commander lays them out. Every field is text as typed; [`Form::query`] reads it and says
//! which field it could not read. "Search archives" and "Everything" sit on the first tab too
//! (RC-100-93); `ev:` before the masks asks Everything as its box does, as in Total Commander.
//! A content plugin's field with its comparison and value sits on the second tab (RC-130-01,
//! `plugin.rs`).
//! "Find duplicate files" with its three criteria sits on the second tab (RC-100-98): name and size
//! are ticked at first, as in Total Commander.

use jiff::{Span, civil::Date};
use rc_engine::{
    SearchQuery,
    search::{ContentQuery, DuplicateQuery, FieldCompare, Filters, KindFilter, TextEncoding},
};

use super::plugin::PluginOffer;
use crate::format::parse_size;

/// Seconds of a day, for "not older than n days".
const DAY_SECS: u64 = 24 * 60 * 60;
/// Before the masks, asks Everything (any case), as Total Commander's `ev:` does.
const EVERYTHING_PREFIX: &str = "ev:";

/// A text field of the form.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    /// "Search for": masks, or a regular expression.
    Name,
    /// "Search in": start folders separated by `;`.
    Start,
    /// Folder levels below a start folder; empty for all.
    Depth,
    /// "Find text"; empty for none.
    Text,
    MinSize,
    MaxSize,
    /// Not older than this many days.
    Days,
    /// Modified on or after this day (`YYYY-MM-DD`).
    After,
    /// Modified on or before this day.
    Before,
    /// What the plugin field is compared with.
    PluginValue,
}

/// A switch of the form.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flag {
    NameRegex,
    NameCase,
    TextCase,
    TextWords,
    TextRegex,
    NotContaining,
    SkipBinary,
    Utf8,
    Utf16Le,
    Utf16Be,
    Windows1252,
    FollowLinks,
    SkipHidden,
    /// "Search archives" (RC-100-93).
    Archives,
    /// "Everything": the candidates from Everything's index (Windows).
    Everything,
    /// "Find duplicate files" (RC-100-98).
    Duplicates,
    /// Duplicates by the same name, size, contents.
    SameName,
    SameSize,
    SameContents,
}

/// An attribute condition: either way, set, or not set.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Tri {
    #[default]
    Any,
    Set,
    Unset,
}

impl Tri {
    pub const ALL: [Self; 3] = [Self::Any, Self::Set, Self::Unset];

    fn wanted(self) -> Option<bool> {
        match self {
            Self::Any => None,
            Self::Set => Some(true),
            Self::Unset => Some(false),
        }
    }
}

/// An attribute with a [`Tri`] condition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Attribute {
    Hidden,
    Readonly,
    System,
    Archive,
}

/// The dialog's fields.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Form {
    pub name: String,
    pub name_regex: bool,
    pub name_case: bool,
    pub start: String,
    pub depth: String,
    pub text: String,
    pub text_case: bool,
    pub text_words: bool,
    pub text_regex: bool,
    pub not_containing: bool,
    pub skip_binary: bool,
    pub utf8: bool,
    pub utf16_le: bool,
    pub utf16_be: bool,
    pub windows1252: bool,
    pub min_size: String,
    pub max_size: String,
    pub days: String,
    pub after: String,
    pub before: String,
    pub kind: KindFilter,
    pub hidden: Tri,
    pub readonly: Tri,
    pub system: Tri,
    pub archive: Tri,
    /// The plugin field asked for; `None` for no condition.
    pub plugin: Option<PluginOffer>,
    pub plugin_compare: FieldCompare,
    pub plugin_value: String,
    pub follow_links: bool,
    pub skip_hidden: bool,
    pub archives: bool,
    pub everything: bool,
    pub duplicates: bool,
    pub same_name: bool,
    pub same_size: bool,
    pub same_contents: bool,
}

impl Form {
    /// A form that searches `start` for every name, as Alt+F7 opens it.
    pub fn starting_in(start: String) -> Self {
        Self {
            name: "*.*".to_owned(),
            start,
            same_name: true,
            same_size: true,
            ..Self::default()
        }
    }

    pub fn text_mut(&mut self, field: Field) -> &mut String {
        match field {
            Field::Name => &mut self.name,
            Field::Start => &mut self.start,
            Field::Depth => &mut self.depth,
            Field::Text => &mut self.text,
            Field::MinSize => &mut self.min_size,
            Field::MaxSize => &mut self.max_size,
            Field::Days => &mut self.days,
            Field::After => &mut self.after,
            Field::Before => &mut self.before,
            Field::PluginValue => &mut self.plugin_value,
        }
    }

    pub fn flag_mut(&mut self, flag: Flag) -> &mut bool {
        match flag {
            Flag::NameRegex => &mut self.name_regex,
            Flag::NameCase => &mut self.name_case,
            Flag::TextCase => &mut self.text_case,
            Flag::TextWords => &mut self.text_words,
            Flag::TextRegex => &mut self.text_regex,
            Flag::NotContaining => &mut self.not_containing,
            Flag::SkipBinary => &mut self.skip_binary,
            Flag::Utf8 => &mut self.utf8,
            Flag::Utf16Le => &mut self.utf16_le,
            Flag::Utf16Be => &mut self.utf16_be,
            Flag::Windows1252 => &mut self.windows1252,
            Flag::FollowLinks => &mut self.follow_links,
            Flag::SkipHidden => &mut self.skip_hidden,
            Flag::Archives => &mut self.archives,
            Flag::Everything => &mut self.everything,
            Flag::Duplicates => &mut self.duplicates,
            Flag::SameName => &mut self.same_name,
            Flag::SameSize => &mut self.same_size,
            Flag::SameContents => &mut self.same_contents,
        }
    }

    pub fn tri_mut(&mut self, attribute: Attribute) -> &mut Tri {
        match attribute {
            Attribute::Hidden => &mut self.hidden,
            Attribute::Readonly => &mut self.readonly,
            Attribute::System => &mut self.system,
            Attribute::Archive => &mut self.archive,
        }
    }

    /// The start folders as typed, each trimmed; empty ones dropped.
    pub fn start_folders(&self) -> Vec<String> {
        self.start
            .split(';')
            .map(str::trim)
            .filter(|folder| !folder.is_empty())
            .map(str::to_owned)
            .collect()
    }

    /// Whether the search asks Everything: its box is ticked, or `ev:` stands before the masks.
    pub fn wants_everything(&self) -> bool {
        self.everything || masks(&self.name).0
    }

    /// The search the fields describe, or the first field that does not read.
    ///
    /// # Errors
    ///
    /// The field whose text is no size, number or date.
    pub fn query(&self) -> Result<SearchQuery, Field> {
        let content = (!self.text.is_empty()).then(|| ContentQuery {
            text: self.text.clone(),
            regex: self.text_regex,
            case_sensitive: self.text_case,
            whole_words: self.text_words,
            encodings: self.encodings(),
            not_containing: self.not_containing,
            skip_binary: self.skip_binary,
        });
        let filters = Filters {
            kind: self.kind,
            min_size: optional(&self.min_size, parse_size).ok_or(Field::MinSize)?,
            max_size: optional(&self.max_size, parse_size).ok_or(Field::MaxSize)?,
            modified_after: optional(&self.after, |day| day_start(day, 0)).ok_or(Field::After)?,
            // The last second of the day; a day that ends at the epoch is no date to search.
            modified_before: optional(&self.before, |day| day_start(day, 1)?.checked_sub(1))
                .ok_or(Field::Before)?,
            max_age_secs: optional(&self.days, |days| {
                days.parse::<u64>().ok()?.checked_mul(DAY_SECS)
            })
            .ok_or(Field::Days)?,
            hidden: self.hidden.wanted(),
            readonly: self.readonly.wanted(),
            system: self.system.wanted(),
            archive: self.archive.wanted(),
            mode_bits: None,
        };
        Ok(SearchQuery {
            name: masks(&self.name).1.to_owned(),
            name_regex: self.name_regex,
            case_sensitive: self.name_case,
            content,
            filters,
            field: self.plugin_query()?,
            max_depth: optional(&self.depth, |depth| depth.parse().ok()).ok_or(Field::Depth)?,
            follow_symlinks: self.follow_links,
            skip_hidden: self.skip_hidden,
            archives: self.archives,
            duplicates: self.duplicates.then_some(DuplicateQuery {
                name: self.same_name,
                size: self.same_size,
                content: self.same_contents,
            }),
        })
    }

    /// The encodings ticked; none is "automatic".
    fn encodings(&self) -> Vec<TextEncoding> {
        [
            (self.utf8, TextEncoding::Utf8),
            (self.utf16_le, TextEncoding::Utf16Le),
            (self.utf16_be, TextEncoding::Utf16Be),
            (self.windows1252, TextEncoding::Windows1252),
        ]
        .into_iter()
        .filter_map(|(ticked, encoding)| ticked.then_some(encoding))
        .collect()
    }
}

/// The masks of "Search for", trimmed, and whether `ev:` stood before them.
fn masks(name: &str) -> (bool, &str) {
    let name = name.trim();
    match name.get(..EVERYTHING_PREFIX.len()) {
        Some(prefix) if prefix.eq_ignore_ascii_case(EVERYTHING_PREFIX) => (
            true,
            name.get(EVERYTHING_PREFIX.len()..)
                .unwrap_or_default()
                .trim_start(),
        ),
        _ => (false, name),
    }
}

/// `None` for an empty field, `Some(None)` for one that does not read, else its value.
fn optional<T>(field: &str, parse: impl FnOnce(&str) -> Option<T>) -> Option<Option<T>> {
    let field = field.trim();
    if field.is_empty() {
        Some(None)
    } else {
        parse(field).map(Some)
    }
}

/// The Unix time of local midnight starting `day` (`YYYY-MM-DD`), `days_later` days on.
fn day_start(day: &str, days_later: u64) -> Option<u64> {
    let date = Date::strptime("%Y-%m-%d", day).ok()?;
    let later = Span::new().try_days(i64::try_from(days_later).ok()?).ok()?;
    let midnight = date.checked_add(later).ok()?.at(0, 0, 0, 0);
    let local = crate::format::from_local(midnight)?;
    u64::try_from(local.as_second()).ok()
}

#[cfg(test)]
#[path = "form_tests.rs"]
mod tests;
