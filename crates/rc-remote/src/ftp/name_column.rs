//! Where the names of a `LIST` answer begin (RC-130-34).
//!
//! A line separates its columns with blanks, and a name may begin with one: `12:00  x` is `x` on
//! a server that puts two blanks there, and ` x` on one that puts one. One line cannot tell, the
//! listing can. A line whose name begins exactly where the usual layout has it ([`NameStart::At`])
//! shows the listing's column; a line with blanks beyond that column ([`NameStart::Beyond`]) then
//! has them in its name. Until such a line came the entry is held back, and at the end of a
//! listing without one the blanks are the server's, not the name's.

use std::collections::HashSet;

use rc_vfs::Entry;

/// No layout has its names further from the date than this: a line that does teaches nothing.
const MAX_COLUMN: usize = 64;

/// Where the name of a line begins, as a column counted from the line's date.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum NameStart {
    /// Exactly in the column the usual layout has it in.
    At(usize),
    /// So many blanks after the column the usual layout has it in.
    Beyond { column: usize, blanks: usize },
    /// Known from the line alone, or not a layout to learn from.
    Given,
}

impl NameStart {
    /// The start of a name that `gap` follows its predecessor with, where the usual layout has
    /// `usual` blanks and its name in `column`.
    pub fn of(gap: &str, usual: usize, column: usize) -> Self {
        if column > MAX_COLUMN || !gap.bytes().all(|byte| byte == b' ') {
            return Self::Given;
        }
        match gap.len().checked_sub(usual) {
            None => Self::Given,
            Some(0) => Self::At(column),
            Some(blanks) => Self::Beyond { column, blanks },
        }
    }
}

/// One line of a listing read: its entry, named without any blanks in front, and where the name begins. A line
/// without an entry (`.` and `..`) still shows the column.
#[derive(Debug)]
pub(crate) struct Line {
    pub(super) entry: Option<Entry>,
    pub(super) start: NameStart,
}

impl Line {
    /// What the line lists, named without the blanks in front.
    pub fn entry(&self) -> Option<&Entry> {
        self.entry.as_ref()
    }
}

/// An entry whose name may begin with blanks.
struct Held {
    entry: Entry,
    column: usize,
    blanks: usize,
}

/// `entry` with `blanks` in front of its name.
fn with_blanks(mut entry: Entry, blanks: usize) -> Entry {
    entry.name.insert_str(0, &" ".repeat(blanks));
    entry.hidden = false;
    entry
}

/// The names of one listing.
#[derive(Default)]
pub(crate) struct Names {
    /// The columns names were seen to begin in.
    columns: HashSet<usize>,
    held: Vec<Held>,
}

impl Names {
    /// Takes the next line; the entries whose names are settled go to `entries`.
    pub fn take(&mut self, line: Line, entries: &mut Vec<Entry>) {
        match line.start {
            NameStart::Given => entries.extend(line.entry),
            NameStart::At(column) => {
                if self.columns.insert(column) {
                    let settled = self.held.extract_if(.., |held| held.column == column);
                    entries.extend(settled.map(|held| with_blanks(held.entry, held.blanks)));
                }
                entries.extend(line.entry);
            }
            NameStart::Beyond { column, blanks } => {
                let Some(entry) = line.entry else { return };
                if self.columns.contains(&column) {
                    entries.push(with_blanks(entry, blanks));
                } else {
                    self.held.push(Held {
                        entry,
                        column,
                        blanks,
                    });
                }
            }
        }
    }

    /// The entries still held at the end of the listing.
    pub fn rest(&mut self) -> impl Iterator<Item = Entry> {
        std::mem::take(&mut self.held)
            .into_iter()
            .map(|held| held.entry)
    }
}

#[cfg(test)]
#[path = "name_column_tests.rs"]
mod tests;
