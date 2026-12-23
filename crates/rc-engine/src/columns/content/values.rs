//! What a panel keeps of its plugin columns: the values of the rows on screen
//! ([`ContentValues`]), those its entries are sorted by ([`ContentOrder`]) and how far a sort
//! that still asks the files is ([`ContentProgress`]).

use std::{cmp::Ordering, collections::HashMap, sync::Arc, time::SystemTime};

use rc_plugin_api::content::Value;
use rc_vfs::Entry;

use crate::{
    PanelState, SortKey,
    columns::PluginField,
    sort::{Names, by_names, compare_names, names_for},
};

/// The values shown, by the entry's name.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ContentValues {
    by_name: HashMap<String, Vec<(PluginField, Value)>>,
}

/// A float in it is finite: the plugin host lets no other through.
impl Eq for ContentValues {}

impl ContentValues {
    /// The value of `field` of the entry `name`.
    #[must_use]
    pub fn get(&self, name: &str, field: &PluginField) -> Option<&Value> {
        self.by_name
            .get(name)?
            .iter()
            .find_map(|(of, value)| (of == field).then_some(value))
    }

    pub(super) fn set(&mut self, name: &str, field: PluginField, value: Value) {
        let values = self.by_name.entry(name.to_owned()).or_default();
        values.retain(|(of, _)| *of != field);
        values.push((field, value));
    }
}

/// The last value of a name's field counts.
impl FromIterator<(String, PluginField, Value)> for ContentValues {
    fn from_iter<T: IntoIterator<Item = (String, PluginField, Value)>>(read: T) -> Self {
        let mut values = Self::default();
        for (name, field, value) in read {
            values.set(&name, field, value);
        }
        values
    }
}

/// How many of the folder's files have answered a sort.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContentProgress {
    pub done: usize,
    pub total: usize,
}

/// A file's value with what tells that the file is still the one it was read from.
#[derive(Debug, Clone, PartialEq)]
struct Read {
    size: u64,
    modified: Option<SystemTime>,
    value: Option<Value>,
}

/// The values of one field a panel's entries are sorted by.
#[derive(Debug, Clone, PartialEq)]
pub struct ContentOrder {
    pub(super) field: PluginField,
    by_name: HashMap<String, Read>,
}

/// As [`ContentValues`].
impl Eq for ContentOrder {}

impl ContentOrder {
    pub(super) fn new(field: PluginField) -> Self {
        Self {
            field,
            by_name: HashMap::new(),
        }
    }

    /// Whether `entry`, as it is now, has answered - with a value or without one.
    pub(super) fn knows(&self, entry: &Entry) -> bool {
        self.by_name
            .get(&entry.name)
            .is_some_and(|read| read.size == entry.size && read.modified == entry.modified)
    }

    pub(super) fn set(&mut self, entry: &Entry, value: Option<Value>) {
        let read = Read {
            size: entry.size,
            modified: entry.modified,
            value,
        };
        self.by_name.insert(entry.name.clone(), read);
    }

    /// What `before` knows of `entry`.
    pub(super) fn keep(&mut self, entry: &Entry, before: &Self) {
        if let Some(read) = before.by_name.get(&entry.name) {
            self.by_name.insert(entry.name.clone(), read.clone());
        }
    }

    fn rank(&self, name: &str) -> Option<Rank<'_>> {
        self.by_name
            .get(name)?
            .value
            .as_ref()
            .map(|value| match value {
                Value::Integer(value) => Rank::Integer(*value),
                Value::Float(value) => Rank::Float(*value),
                Value::Boolean(value) => Rank::Index(u32::from(*value)),
                Value::Choice(at) => Rank::Index(*at),
                // `2025-11-19` and `10:00:00` stand in their order as they are written.
                Value::Date(text) | Value::Time(text) => Rank::Written(text),
                Value::Datetime(text) => text
                    .parse::<jiff::Timestamp>()
                    .map_or(Rank::Written(text), Rank::Instant),
                Value::Text(text) => Rank::Text(text),
            })
    }
}

/// A value as it compares; the values of one field are of one kind.
enum Rank<'a> {
    Integer(i64),
    Float(f64),
    Index(u32),
    Instant(jiff::Timestamp),
    Written(&'a str),
    Text(&'a str),
}

impl Rank<'_> {
    fn kind(&self) -> u8 {
        match self {
            Self::Integer(_) => 0,
            Self::Float(_) => 1,
            Self::Index(_) => 2,
            Self::Instant(_) => 3,
            Self::Written(_) => 4,
            Self::Text(_) => 5,
        }
    }

    fn compare(&self, other: &Self, names: Names) -> Ordering {
        match (self, other) {
            (Self::Integer(a), Self::Integer(b)) => a.cmp(b),
            (Self::Float(a), Self::Float(b)) => a.total_cmp(b),
            (Self::Index(a), Self::Index(b)) => a.cmp(b),
            (Self::Instant(a), Self::Instant(b)) => a.cmp(b),
            (Self::Written(a), Self::Written(b)) => a.cmp(b),
            (Self::Text(a), Self::Text(b)) => compare_names(a, b, names),
            _ => self.kind().cmp(&other.kind()),
        }
    }
}

/// `entries` in panel order by the values in `order`: directories first, by name; then the files
/// with a value, numbers as numbers, choices in the plugin's order, texts as names compare; the
/// files without one last, by name, whichever the direction. Each value is looked up once.
pub(super) fn sort_by_content(
    entries: Vec<Entry>,
    descending: bool,
    names: Names,
    order: &ContentOrder,
) -> Vec<Entry> {
    let mut keyed: Vec<(Option<Rank<'_>>, Entry)> = entries
        .into_iter()
        .map(|entry| {
            let rank = (!entry.is_dir_like())
                .then(|| order.rank(&entry.name))
                .flatten();
            (rank, entry)
        })
        .collect();
    keyed.sort_by(|(a_rank, a), (b_rank, b)| {
        b.is_dir_like()
            .cmp(&a.is_dir_like())
            .then_with(|| match (a_rank, b_rank) {
                (Some(x), Some(y)) => {
                    let by_value = x.compare(y, names).then_with(|| by_names(a, b, names));
                    if descending {
                        by_value.reverse()
                    } else {
                        by_value
                    }
                }
                (Some(_), None) => Ordering::Less,
                (None, Some(_)) => Ordering::Greater,
                (None, None) => by_names(a, b, names),
            })
    });
    keyed.into_iter().map(|(_, entry)| entry).collect()
}

impl PanelState {
    /// The value of `field` of the entry `name`, once a content plugin has read it.
    #[must_use]
    pub fn content_value(&self, name: &str, field: &PluginField) -> Option<&Value> {
        self.columns.content.as_deref()?.get(name, field)
    }

    /// The values the entries are sorted by, with a plugin's field as the key and once every file
    /// has answered for it.
    pub(crate) fn content_sorted(&self) -> Option<&Arc<ContentOrder>> {
        let SortKey::Plugin(field) = self.sort.key else {
            return None;
        };
        self.columns
            .content_order
            .as_ref()
            .filter(|order| order.field == field)
    }

    /// With a plugin's field as the key and its values there, the entries sorted by them, the
    /// quick filter and the cursor's entry kept; anything else stays as it is.
    pub(crate) fn order_by_content(&mut self) {
        let Some(order) = self.content_sorted().cloned() else {
            return;
        };
        let names = names_for(&self.path);
        let sorted = sort_by_content(self.listed().to_vec(), self.sort.descending, names, &order);
        self.take_order(sorted.into());
    }

    /// The listing in another order, the quick filter and the cursor's entry kept.
    pub(super) fn take_order(&mut self, sorted: Arc<[Entry]>) {
        let at = self.cursor_entry().map(|entry| entry.name.clone());
        self.relist(sorted);
        self.cursor = at.and_then(|name| self.index_of(&name)).unwrap_or(0);
    }
}

#[cfg(test)]
#[path = "values_tests.rs"]
mod tests;
