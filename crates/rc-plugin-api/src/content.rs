//! The native side of the `content-plugin` world (RC-120-42): the records of `interface content`
//! and the [`Content`] trait a plugin's logic implements against a [`ContentHost`].
//!
//! A content plugin reads fields from the files its manifest claims (`[match]`) - an image's
//! width, a document's author - for the columns of a column set and for sorting by them. What it
//! answers is data the host checks before anything is shown (`docs/plugins.md`, "Content (WDX)").

use serde::{Deserialize, Serialize};

use crate::{Failure, Source, SourceInfo};

/// The most fields one plugin announces.
pub const MAX_FIELDS: usize = 64;
/// The most units one field has.
pub const MAX_UNITS: usize = 16;
/// The most choices one field has.
pub const MAX_CHOICES: usize = 64;
/// The longest field, unit or choice key, in characters of `a-z0-9_`.
pub const MAX_KEY_CHARS: usize = 32;
/// The longest `text` value, in characters; the host cuts a longer one.
pub const MAX_TEXT_CHARS: usize = 1024;

/// What a field's values are.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FieldType {
    Integer,
    Float,
    Date,
    Time,
    Datetime,
    Boolean,
    Choice,
    Text,
}

/// One field a plugin reads. `name`, `units` and `choices` are keys of its locales
/// (`field.<name>`, `unit.<name>`, `choice.<name>`).
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Field {
    pub name: String,
    #[serde(rename = "type")]
    pub field_type: FieldType,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub units: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<String>,
    /// Sorts largest first.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub descending: bool,
}

/// One value of a file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "type", content = "value")]
pub enum Value {
    Integer(i64),
    /// Finite.
    Float(f64),
    /// `2025-11-19`.
    Date(String),
    /// `10:00:00`.
    Time(String),
    /// RFC 3339, as [`SourceInfo::modified`].
    Datetime(String),
    Boolean(bool),
    /// An index into the field's choices.
    Choice(u32),
    /// At most [`MAX_TEXT_CHARS`] characters.
    Text(String),
}

/// What `get` answers for one wanted (field, unit) pair.
#[derive(Clone, Debug, PartialEq)]
pub enum Answer {
    Value(Value),
    /// The file has no such value.
    Empty,
    /// Slow: to be asked again with `slow_allowed`.
    Delayed,
    Failed(Failure),
}

/// What the host gives a content plugin.
pub trait ContentHost {
    /// A line of the plugin's log.
    fn log(&mut self, level: &str, message: &str);
    /// The value of a declared setting.
    fn setting(&mut self, name: &str) -> Option<String>;
    /// The file's name, size and time.
    fn info(&mut self, src: Source) -> SourceInfo;
    /// At most 1 MiB of the file from `offset`.
    fn read_at(&mut self, src: Source, offset: u64, length: u32) -> Result<Vec<u8>, Failure>;
    /// The person left the folder or scrolled on.
    fn should_stop(&mut self) -> bool;
}

/// The logic of a content plugin: `interface content`. A store lives for one panel folder.
pub trait Content {
    /// The plugin's fields, at most [`MAX_FIELDS`]; the same for one version of the plugin.
    fn fields(&mut self) -> Vec<Field>;

    /// One answer per wanted (field, unit) pair, in their order.
    fn get(
        &mut self,
        host: &mut dyn ContentHost,
        src: Source,
        wanted: &[(u32, u32)],
        slow_allowed: bool,
    ) -> Vec<Answer>;
}
