//! A content plugin: the number of lines, the length, the line ending and the first line of a text
//! file, for rCommander's columns.
//!
//! What the host promises, and what this plugin makes of it:
//!
//! - **The fields are a fixed list** ([`FIELDS`]), asked for once per installed version. `get`
//!   names a field by its place in it.
//! - **One call, one file, several values.** Everything asked for in one call comes from one read
//!   of the file.
//! - **What is slow is said so.** The first line is in the first few bytes; the lines of a large
//!   file are only counted once slow values are allowed.
//! - **Moving on cancels.** Each window asks `should-stop` first.
//!
//! The logic is plain Rust over the shapes of `types.rs`; `src/guest.rs` translates it into the
//! contract.

pub mod types;

#[cfg(target_arch = "wasm32")]
mod guest;

use types::{Answer, Failure, FailureKind, Field, FieldType, Source, Value};

/// The code of a file that is no text; `locales/en.json` has its text.
pub const NOT_TEXT: &str = "{{PLUGIN_ID}}.not_text";

/// What `fields` answers.
pub const FIELDS: [Field; 4] = [
    Field {
        name: "lines",
        field_type: FieldType::Integer,
        units: &[],
        choices: &[],
        descending: true,
    },
    Field {
        name: "line_ending",
        field_type: FieldType::Choice,
        units: &[],
        choices: &["none", "lf", "crlf", "mixed"],
        descending: false,
    },
    Field {
        name: "first_line",
        field_type: FieldType::Text,
        units: &[],
        choices: &[],
        descending: false,
    },
    Field {
        name: "length",
        field_type: FieldType::Integer,
        units: &["characters", "words"],
        choices: &[],
        descending: true,
    },
];

/// A file up to this size is counted right away; a larger one is slow.
pub const QUICK_BYTES: u64 = 256 * 1024;

/// The first line is looked for in this many bytes; rCommander cuts a text at 1024 characters.
const FIRST_LINE_BYTES: u32 = 4096;

/// The most bytes one `read-at` hands over.
const WINDOW: u32 = 1024 * 1024;

/// What one read through the file finds.
#[derive(Clone, Copy, Debug, Default)]
struct Counted {
    /// Line ends without a carriage return before them.
    lf: i64,
    crlf: i64,
    characters: i64,
    words: i64,
    /// Whether text follows the last line end.
    open_line: bool,
}

/// One answer per wanted (field, unit) pair, in their order; the unit is a place in the field's
/// `units`, 0 for a field without.
pub fn get<S: Source>(src: &mut S, wanted: &[(u32, u32)], slow_allowed: bool) -> Vec<Answer> {
    // Read at most once per call, whichever fields need it.
    let mut counted = None;
    wanted
        .iter()
        .map(|(field, unit)| match (field, unit) {
            (0 | 1 | 3, _) if src.size() > QUICK_BYTES && !slow_allowed => Answer::Delayed,
            (0 | 1, 0) | (3, 0 | 1) => match counted.get_or_insert_with(|| count(src)) {
                Ok(found) => Answer::Value(match (field, unit) {
                    (0, _) => Value::Integer(lines(*found)),
                    (1, _) => Value::Choice(line_ending(*found)),
                    (_, 0) => Value::Integer(found.characters),
                    _ => Value::Integer(found.words),
                }),
                Err(failure) => Answer::Failed(failure.clone()),
            },
            (2, 0) => first_line(src).unwrap_or_else(Answer::Failed),
            _ => Answer::Failed(Failure::of(FailureKind::NotFound)),
        })
        .collect()
}

fn lines(counted: Counted) -> i64 {
    counted.lf + counted.crlf + i64::from(counted.open_line)
}

/// The index of the line ending in the field's `choices`.
fn line_ending(counted: Counted) -> u32 {
    match (counted.lf > 0, counted.crlf > 0) {
        (false, false) => 0,
        (true, false) => 1,
        (false, true) => 2,
        (true, true) => 3,
    }
}

fn count<S: Source>(src: &mut S) -> Result<Counted, Failure> {
    let mut counted = Counted::default();
    let mut offset = 0;
    // As if a line had ended before the file: its first letter starts a word.
    let mut previous = b'\n';
    while offset < src.size() {
        if src.should_stop() {
            return Err(Failure::of(FailureKind::Cancelled));
        }
        let window = src.read_at(offset, WINDOW)?;
        if window.is_empty() {
            break;
        }
        check_text(&window)?;
        for byte in &window {
            // Every byte of UTF-8 but the ones that continue a character.
            counted.characters += i64::from(byte & 0xc0 != 0x80);
            if previous.is_ascii_whitespace() && !byte.is_ascii_whitespace() {
                counted.words += 1;
            }
            if *byte == b'\n' {
                if previous == b'\r' {
                    counted.crlf += 1;
                } else {
                    counted.lf += 1;
                }
            }
            previous = *byte;
        }
        counted.open_line = previous != b'\n';
        offset += window.len() as u64;
    }
    Ok(counted)
}

fn first_line<S: Source>(src: &mut S) -> Result<Answer, Failure> {
    let head = src.read_at(0, FIRST_LINE_BYTES)?;
    check_text(&head)?;
    let line = head.split(|byte| *byte == b'\n').next().unwrap_or_default();
    let line = String::from_utf8_lossy(line);
    let line = line.trim_start_matches('\u{feff}').trim();
    Ok(if line.is_empty() {
        Answer::Empty
    } else {
        Answer::Value(Value::Text(line.to_owned()))
    })
}

/// A zero byte is in no text file this plugin reads.
fn check_text(bytes: &[u8]) -> Result<(), Failure> {
    if bytes.contains(&0) {
        return Err(Failure {
            kind: FailureKind::NotSupported,
            code: Some(NOT_TEXT.to_owned()),
        });
    }
    Ok(())
}

#[cfg(test)]
#[path = "lib_tests.rs"]
mod tests;
