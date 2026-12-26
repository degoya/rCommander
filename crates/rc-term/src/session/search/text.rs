//! What is looked for and the terminal's cells as text to look in: a wide character is one, a
//! letter with its combining marks is its composed form (`e` and U+0301 is found as U+00E9 and
//! the other way round), and a line the terminal wrapped goes on in the next row.

use std::fmt;

use alacritty_terminal::{
    grid::{Dimensions as _, Grid},
    index::{Column, Line},
    term::cell::{Cell, Flags},
};
use unicode_normalization::UnicodeNormalization as _;

/// The most characters of a text that is looked for.
pub const MAX_QUERY: usize = 256;

/// What a terminal is searched for: the text as typed, no pattern. Its `Debug` leaves the text
/// out - people look for tokens and passwords that way, too.
#[derive(Clone, PartialEq, Eq)]
pub struct SearchQuery {
    pub text: String,
    /// Whether a capital letter is another one.
    pub case_sensitive: bool,
}

impl fmt::Debug for SearchQuery {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SearchQuery")
            .field("case_sensitive", &self.case_sensitive)
            .finish_non_exhaustive()
    }
}

/// A text prepared for the comparison.
pub(super) struct Needle {
    chars: Vec<char>,
    fold: bool,
}

impl Needle {
    /// `None` when there is nothing to look for. A line break cannot be found and is left out.
    pub(super) fn new(query: &SearchQuery) -> Option<Self> {
        let fold = !query.case_sensitive;
        let mut chars = Vec::new();
        let typed = query.text.chars().filter(|c| !c.is_control());
        for c in typed.take(MAX_QUERY).nfc() {
            folded(c, fold, |c| chars.push(c));
        }
        (!chars.is_empty()).then_some(Self { chars, fold })
    }

    pub(super) fn len(&self) -> usize {
        self.chars.len()
    }

    /// Whether `units` begins with the text.
    pub(super) fn starts(&self, units: &[Unit]) -> bool {
        units.len() >= self.chars.len()
            && self
                .chars
                .iter()
                .zip(units)
                .all(|(wanted, unit)| *wanted == unit.c)
    }
}

/// Where a cell is: its line's lasting number (`session/lines.rs`) and its column.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Place {
    pub(super) line: i64,
    pub(super) column: usize,
}

/// One character to compare and the cell it is from.
#[derive(Clone, Copy)]
pub(super) struct Unit {
    pub(super) c: char,
    pub(super) at: Place,
    /// The last column the cell takes: its own, or the one after it for a wide character.
    pub(super) last: usize,
}

/// Adds the characters of the grid's line `row` to `units` as line `number`, without the blanks
/// at its end; whether the text goes on in the next row.
pub(super) fn read_row(
    grid: &Grid<Cell>,
    row: Line,
    number: i64,
    needle: &Needle,
    units: &mut Vec<Unit>,
) -> bool {
    let cells = &grid[row];
    let columns = grid.columns();
    let mut end = units.len();
    for column in 0..columns {
        let cell = &cells[Column(column)];
        if cell
            .flags
            .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
        {
            continue;
        }
        let at = Place {
            line: number,
            column,
        };
        let last = column + usize::from(cell.flags.contains(Flags::WIDE_CHAR));
        // What the terminal does not show is not found either.
        let c = if cell.c == '\t' || cell.flags.contains(Flags::HIDDEN) {
            ' '
        } else {
            cell.c
        };
        let mut push = |c| units.push(Unit { c, at, last });
        match cell.zerowidth() {
            Some(marks) if !cell.flags.contains(Flags::HIDDEN) => {
                for c in std::iter::once(c).chain(marks.iter().copied()).nfc() {
                    folded(c, needle.fold, &mut push);
                }
                end = units.len();
                continue;
            }
            _ if c.is_ascii() => folded(c, needle.fold, &mut push),
            _ => {
                for c in std::iter::once(c).nfc() {
                    folded(c, needle.fold, &mut push);
                }
            }
        }
        if c != ' ' {
            end = units.len();
        }
    }
    let wraps = columns
        .checked_sub(1)
        .is_some_and(|last| cells[Column(last)].flags.contains(Flags::WRAPLINE));
    if !wraps {
        units.truncate(end);
    }
    wraps
}

/// Hands `c` to `push`, in lower case with `fold`.
fn folded(c: char, fold: bool, mut push: impl FnMut(char)) {
    if !fold {
        push(c);
    } else if c.is_ascii() {
        push(c.to_ascii_lowercase());
    } else {
        c.to_lowercase().for_each(push);
    }
}
