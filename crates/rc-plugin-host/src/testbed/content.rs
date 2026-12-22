//! The test bed of the content world (RC-120-42): content plugins that announce fields and answer
//! values, and ones that answer too many, break a value's rules, crash or never end - written as
//! WebAssembly text like the compare world's bed.
//!
//! Layouts of the canonical ABI, beyond the viewer bed's: both exports answer a plain list, so
//! the return area holds its pointer at `RET` and its length behind it, no discriminant.
//!
//! - A `field` is [`FIELD_BYTES`] (32) bytes: `name` (ptr, len) at 0, `type` at 8, `units`
//!   (ptr, len) at 12, `choices` at 20, `descending` at 28.
//! - An `answer` is [`ANSWER_BYTES`] (32) bytes: its case at 0, the payload at 8 - a `value` is
//!   its case at 8 and its payload at 16; a `failure` its kind at 8, `code` (tag, ptr, len) at
//!   12, `params` (ptr, len) at 24.

use std::fmt::Write as _;

use super::{DATA, HEAP, READ_RET, REALLOC, RET, component_of};

/// The size of one `field`.
pub const FIELD_BYTES: u32 = 32;
/// The size of one `answer`.
pub const ANSWER_BYTES: u32 = 32;
/// The WIT enum index of `failure-kind`'s `not-supported`.
pub const NOT_SUPPORTED: u8 = 3;
/// How many pairs [`ContentBed::new`]'s `get` answers at most.
const EMPTY_ANSWERS: usize = 64;

/// The exports of `interface content`.
#[derive(Clone, Copy, Debug)]
pub enum Export {
    Fields,
    Get,
}

/// One field a bed announces; `kind` is the index of the WIT `field-type` ([`field_type`]).
#[derive(Clone, Copy, Debug)]
pub struct BedField<'a> {
    pub name: &'a str,
    pub kind: u8,
    pub units: &'a [&'a str],
    pub choices: &'a [&'a str],
    pub descending: bool,
}

impl<'a> BedField<'a> {
    /// The field `name` of the WIT type `kind`, without units or choices.
    #[must_use]
    pub fn new(name: &'a str, kind: &str) -> Self {
        Self {
            name,
            kind: field_type(kind),
            units: &[],
            choices: &[],
            descending: false,
        }
    }
}

/// The index of a type in the WIT enum `field-type`; the cases of `value` are in the same order.
#[must_use]
pub fn field_type(name: &str) -> u8 {
    [
        "integer", "float", "date", "time", "datetime", "boolean", "choice", "text",
    ]
    .iter()
    .position(|known| *known == name)
    .and_then(|index| u8::try_from(index).ok())
    .expect("a field type of the contract")
}

/// One answer a bed gives.
#[derive(Clone, Copy, Debug)]
pub enum BedAnswer<'a> {
    Integer(i64),
    Float(f64),
    Date(&'a str),
    Time(&'a str),
    Datetime(&'a str),
    Boolean(bool),
    Choice(u32),
    Text(&'a str),
    Empty,
    Delayed,
    /// `failed(failure { kind, code: some(code), params: [] })`.
    Failed(u8, &'a str),
}

/// One content plugin component, built from a body per export.
pub struct ContentBed {
    data: Vec<(u32, Vec<u8>)>,
    next: u32,
    fields: String,
    get: String,
    version: &'static str,
}

impl Default for ContentBed {
    fn default() -> Self {
        Self::new()
    }
}

impl ContentBed {
    /// A plugin that works and finds nothing: one integer field `width`, `empty` for every pair
    /// asked for.
    pub fn new() -> Self {
        let mut bed = Self {
            data: Vec::new(),
            next: DATA,
            fields: String::new(),
            get: String::new(),
            version: rc_plugin_api::API_VERSION,
        };
        let (at, _) = bed.answer_data(&[BedAnswer::Empty; EMPTY_ANSWERS]);
        bed.get = list(at, "(local.get 2)");
        bed.fields(&[BedField::new("width", "integer")])
    }

    /// Places `bytes` in a data segment; answers its pointer and length.
    pub fn data(&mut self, bytes: &[u8]) -> (u32, u32) {
        let at = self.next;
        let length = u32::try_from(bytes.len()).expect("small data");
        self.next = (at + length + 7) & !7;
        assert!(self.next <= HEAP, "test bed data overlaps the heap");
        self.data.push((at, bytes.to_vec()));
        (at, length)
    }

    /// Replaces the body of `export`; it leaves the pointer of the list it answers.
    pub fn body(mut self, export: Export, body: impl Into<String>) -> Self {
        match export {
            Export::Fields => self.fields = body.into(),
            Export::Get => self.get = body.into(),
        }
        self
    }

    /// `fields` answering `fields`.
    #[must_use]
    pub fn fields(mut self, fields: &[BedField<'_>]) -> Self {
        let mut bytes = Vec::with_capacity(fields.len() * FIELD_BYTES as usize);
        for field in fields {
            let name = self.data(field.name.as_bytes());
            let units = self.strings(field.units);
            let choices = self.strings(field.choices);
            let mut record = [0_u8; FIELD_BYTES as usize];
            put(&mut record, 0, name);
            record[8] = field.kind;
            put(&mut record, 12, units);
            put(&mut record, 20, choices);
            record[28] = u8::from(field.descending);
            bytes.extend_from_slice(&record);
        }
        let (at, _) = self.data(&bytes);
        self.fields = list(at, &format!("(i32.const {})", fields.len()));
        self
    }

    /// `get` answering `answers`, whatever it is asked for.
    #[must_use]
    pub fn answers(mut self, answers: &[BedAnswer<'_>]) -> Self {
        self.get = self.answering(answers);
        self
    }

    /// `get` answering `first` while slow values are not allowed and `slow` once they are.
    #[must_use]
    pub fn slow(mut self, first: &[BedAnswer<'_>], slow: &[BedAnswer<'_>]) -> Self {
        let first = self.answering(first);
        let slow = self.answering(slow);
        self.get = format!("(if (result i32) (local.get 3)\n(then {slow})\n(else {first}))");
        self
    }

    /// `get` answering one integer: the first byte of the file it was handed.
    #[must_use]
    pub fn first_byte(mut self) -> Self {
        let (at, _) = self.answer_data(&[BedAnswer::Integer(0)]);
        self.get = format!(
            "(call $read_at (local.get 0) (i64.const 0) (i32.const 1) (i32.const {READ_RET}))\n\
             (i64.store (i32.const {}) (i64.load8_u (i32.load (i32.const {}))))\n{}",
            at + 16,
            READ_RET + 4,
            list(at, "(i32.const 1)")
        );
        self
    }

    /// Builds the component against contract `version`.
    pub fn contract(mut self, version: &'static str) -> Self {
        self.version = version;
        self
    }

    /// The core module as text; it imports a function only when a body calls it.
    pub fn core_text(&self) -> String {
        let version = self.version;
        let mut text = String::from("(module\n");
        for (name, import) in [
            (
                "$log",
                "host@V\" \"log\" (func $log (param i32 i32 i32 i32))",
            ),
            (
                "$read_at",
                "source@V\" \"read-at\" (func $read_at (param i32 i64 i32 i32))",
            ),
            (
                "$should_stop",
                "source@V\" \"should-stop\" (func $should_stop (result i32))",
            ),
            (
                "$setting",
                "settings@V\" \"setting\" (func $setting (param i32 i32 i32))",
            ),
        ] {
            if self.fields.contains(name) || self.get.contains(name) {
                let import = import.replacen('V', version, 1);
                let _ = writeln!(text, "(import \"rcommander:plugin/{import})");
            }
        }
        text.push_str("(memory (export \"memory\") 1)\n");
        let _ = writeln!(text, "(global $heap (mut i32) (i32.const {HEAP}))");
        for (at, bytes) in &self.data {
            let escaped: String = bytes.iter().map(|byte| format!("\\{byte:02x}")).collect();
            let _ = writeln!(text, "(data (i32.const {at}) \"{escaped}\")");
        }
        text.push_str(REALLOC);
        let _ = writeln!(
            text,
            "(func (export \"rcommander:plugin/content@{version}#fields\") (result i32)\n{})",
            self.fields
        );
        // src, wanted (ptr, len), slow-allowed
        let _ = writeln!(
            text,
            "(func (export \"rcommander:plugin/content@{version}#get\") \
             (param i32 i32 i32 i32) (result i32)\n{})",
            self.get
        );
        text.push_str(")\n");
        text
    }

    /// The component.
    pub fn build(&self) -> Vec<u8> {
        component_of(&self.core_text(), self.version, "content-plugin")
    }

    /// Places a `list<string>`; answers its pointer and count.
    fn strings(&mut self, texts: &[&str]) -> (u32, u32) {
        let placed: Vec<(u32, u32)> = texts
            .iter()
            .map(|text| self.data(text.as_bytes()))
            .collect();
        let (at, _) = self.data(&super::list_bytes(&placed));
        (at, u32::try_from(texts.len()).expect("few strings"))
    }

    /// The body answering `answers`.
    fn answering(&mut self, answers: &[BedAnswer<'_>]) -> String {
        let (at, count) = self.answer_data(answers);
        list(at, &format!("(i32.const {count})"))
    }

    /// Places a `list<answer>`; answers its pointer and count.
    fn answer_data(&mut self, answers: &[BedAnswer<'_>]) -> (u32, u32) {
        let mut bytes = Vec::with_capacity(answers.len() * ANSWER_BYTES as usize);
        for answer in answers {
            bytes.extend_from_slice(&self.answer(answer));
        }
        let (at, _) = self.data(&bytes);
        (at, u32::try_from(answers.len()).expect("few answers"))
    }

    fn answer(&mut self, answer: &BedAnswer<'_>) -> [u8; ANSWER_BYTES as usize] {
        let mut record = [0_u8; ANSWER_BYTES as usize];
        let (kind, payload) = match *answer {
            BedAnswer::Integer(value) => ("integer", value.to_le_bytes()),
            BedAnswer::Float(value) => ("float", value.to_le_bytes()),
            BedAnswer::Boolean(value) => ("boolean", u64::from(value).to_le_bytes()),
            BedAnswer::Choice(index) => ("choice", u64::from(index).to_le_bytes()),
            BedAnswer::Date(text) => ("date", self.pair(text)),
            BedAnswer::Time(text) => ("time", self.pair(text)),
            BedAnswer::Datetime(text) => ("datetime", self.pair(text)),
            BedAnswer::Text(text) => ("text", self.pair(text)),
            BedAnswer::Empty => {
                record[0] = 1;
                return record;
            }
            BedAnswer::Delayed => {
                record[0] = 2;
                return record;
            }
            BedAnswer::Failed(kind, code) => {
                let code = self.data(code.as_bytes());
                record[0] = 3;
                record[8] = kind;
                record[12] = 1;
                put(&mut record, 16, code);
                return record;
            }
        };
        record[8] = field_type(kind);
        record[16..24].copy_from_slice(&payload);
        record
    }

    /// Places `text`; answers its pointer and length as they lie in a record.
    fn pair(&mut self, text: &str) -> [u8; 8] {
        let mut bytes = [0_u8; 8];
        let placed = self.data(text.as_bytes());
        put(&mut bytes, 0, placed);
        bytes
    }
}

/// Writes a (ptr, len) at `at` of `record`.
fn put(record: &mut [u8], at: usize, (pointer, length): (u32, u32)) {
    record[at..at + 4].copy_from_slice(&pointer.to_le_bytes());
    record[at + 4..at + 8].copy_from_slice(&length.to_le_bytes());
}

/// The list at `at` with as many elements as the instruction `count` leaves.
#[must_use]
pub fn list(at: u32, count: &str) -> String {
    format!(
        "(i32.store (i32.const {RET}) (i32.const {at}))\n\
         (i32.store (i32.const {}) {count})\n(i32.const {RET})",
        RET + 4
    )
}
