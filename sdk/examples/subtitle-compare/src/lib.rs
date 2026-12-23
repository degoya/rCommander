//! Subtitle compare: an example of a compare plugin. Two SubRip files (`.srt`) are compared cue by
//! cue: which subtitles are new, which are gone, which say something else and which only appear at
//! another time.
//!
//! What rCommander promises a compare plugin, and what it expects:
//!
//! - It is asked only for two files whose names both match `[match]`, `a` the old one and `b` the
//!   new one, and reaches nothing but these two.
//! - The answer stands beside the line diff, which stays rCommander's. A refusal leaves the person
//!   with the line diff alone, so refusing is better than guessing.
//! - At most [`MAX_CHANGES`] changes are listed. A longer list is refused as a whole: list the
//!   first ones, count them all and set `truncated`.
//! - A line of a change is where a click jumps to in the text.
//!
//! [`srt`] reads a file, [`compare`] pairs the cues of both. `guest.rs` reads the two files through
//! rCommander and translates the answer into the contract.

pub mod srt;
pub mod types;

#[cfg(target_arch = "wasm32")]
mod guest;

use std::collections::{BTreeMap, VecDeque};

use srt::{Cue, Srt, shown};
use types::{Change, ChangeKind, Comparison, Failure, Notice, Summary};

/// The most changes one answer lists.
pub const MAX_CHANGES: usize = 10_000;

/// A file that is not UTF-8 text. `locales/` has the texts of the codes.
pub const NOT_UTF8: &str = "01a2a278-b9de-7342-81a3-344bfd7654ca.not_utf8";
/// A file with lines and not one cue.
pub const NOT_SRT: &str = "01a2a278-b9de-7342-81a3-344bfd7654ca.not_srt";
/// Blocks of the old file that are no cue, as a notice; a code per file, so that a translation
/// needs no word put into it.
pub const UNREADABLE_OLD: &str = "01a2a278-b9de-7342-81a3-344bfd7654ca.unreadable_old";
/// Blocks of the new file that are no cue.
pub const UNREADABLE_NEW: &str = "01a2a278-b9de-7342-81a3-344bfd7654ca.unreadable_new";

/// The changes from `old` to `new`, in the order of their times.
///
/// # Errors
///
/// One of them is not UTF-8 text or holds no subtitles. An empty file is one without subtitles
/// yet, and no error.
pub fn compare(old: &[u8], new: &[u8]) -> Result<Comparison, Failure> {
    let (old, new) = (read(old)?, read(new)?);
    let notices = [(&old, UNREADABLE_OLD), (&new, UNREADABLE_NEW)]
        .into_iter()
        .filter_map(|(srt, code)| notice(srt, code))
        .collect();
    let mut found = changes(&old.cues, &new.cues);
    found.sort_by_key(Found::time);
    // Counted before the list is cut: the numbers are true even when the list is not whole.
    let mut summary = Summary {
        truncated: found.len() > MAX_CHANGES,
        ..Summary::default()
    };
    for change in &found {
        match change.kind {
            ChangeKind::Added => summary.added += 1,
            ChangeKind::Removed => summary.removed += 1,
            ChangeKind::Changed => summary.changed += 1,
            ChangeKind::Moved => summary.moved += 1,
        }
    }
    Ok(Comparison {
        summary,
        changes: found.iter().take(MAX_CHANGES).map(Found::written).collect(),
        notices,
    })
}

fn read(bytes: &[u8]) -> Result<Srt, Failure> {
    let text = std::str::from_utf8(bytes).map_err(|_| Failure::bad(NOT_UTF8))?;
    let srt = srt::read(text);
    if srt.cues.is_empty() && !srt.unreadable.is_empty() {
        return Err(Failure::bad(NOT_SRT));
    }
    Ok(srt)
}

/// One notice for all blocks of a file that are no cue: a thousand of them are one thing to know.
fn notice(srt: &Srt, code: &'static str) -> Option<Notice> {
    let first = srt.unreadable.first()?;
    Some(Notice {
        code,
        params: vec![
            ("count".to_owned(), srt.unreadable.len().to_string()),
            ("line".to_owned(), first.to_string()),
        ],
    })
}

/// A change as the cues it is about; its texts are written only for those that are listed.
struct Found<'a> {
    kind: ChangeKind,
    was: Option<&'a Cue>,
    is: Option<&'a Cue>,
}

fn changes<'a>(old: &'a [Cue], new: &'a [Cue]) -> Vec<Found<'a>> {
    let mut pairs = Pairs {
        old: vec![None; old.len()],
        new: vec![None; new.len()],
    };
    // From the surest pairing to the least: a cue that is the same, then its text at another time,
    // then another text at its time. With the time first, a file shifted by one cue would look
    // rewritten from its first line to its last.
    pairs.find(old, new, |cue| (cue.start, cue.text.as_str()));
    pairs.find(old, new, |cue| cue.text.as_str());
    pairs.find(old, new, |cue| cue.start);

    let mut found = Vec::new();
    for (was, partner) in old.iter().zip(&pairs.old) {
        let is = partner.map(|at| &new[at]);
        if let Some(kind) = is.map_or(Some(ChangeKind::Removed), |is| paired(was, is)) {
            found.push(Found {
                kind,
                was: Some(was),
                is,
            });
        }
    }
    for (is, partner) in new.iter().zip(&pairs.new) {
        if partner.is_none() {
            found.push(Found {
                kind: ChangeKind::Added,
                was: None,
                is: Some(is),
            });
        }
    }
    found
}

/// What became of a cue that is in both files; `None` when nothing did.
fn paired(was: &Cue, is: &Cue) -> Option<ChangeKind> {
    if was.text != is.text {
        Some(ChangeKind::Changed)
    } else if was.start != is.start {
        Some(ChangeKind::Moved)
    } else if was.end != is.end {
        Some(ChangeKind::Changed)
    } else {
        None
    }
}

impl Found<'_> {
    /// Where the change stands: the time of the old cue, of the new one when there is no old one.
    fn time(&self) -> u64 {
        self.was.or(self.is).map_or(0, |cue| cue.start)
    }

    /// The change as the contract has it.
    fn written(&self) -> Change {
        // What of the cue differs, and with it what the values show.
        let (column, value): (Option<&str>, fn(&Cue) -> String) = match (self.was, self.is) {
            (Some(was), Some(is)) if was.text != is.text => (Some("text"), one_line),
            (Some(was), Some(is)) if was.start != is.start => (Some("time"), span),
            (Some(_), Some(_)) => (Some("end"), |cue| shown(cue.end)),
            _ => (None, one_line),
        };
        // The text starts on the line after the times.
        let below = u32::from(column == Some("text"));
        Change {
            kind: self.kind,
            path: shown(self.time()),
            column: column.map(str::to_owned),
            old_value: self.was.map(value),
            new_value: self.is.map(value),
            old_line: self.was.map(|cue| cue.line + below),
            new_line: self.is.map(|cue| cue.line + below),
        }
    }
}

/// Which cue of the other file each cue belongs to.
struct Pairs {
    old: Vec<Option<usize>>,
    new: Vec<Option<usize>>,
}

impl Pairs {
    /// Pairs the cues still alone that have the same `key`, the first with the first.
    fn find<'a, K: Ord>(&mut self, old: &'a [Cue], new: &'a [Cue], key: impl Fn(&'a Cue) -> K) {
        let mut free: BTreeMap<K, VecDeque<usize>> = BTreeMap::new();
        for (at, cue) in new.iter().enumerate() {
            if self.new[at].is_none() {
                free.entry(key(cue)).or_default().push_back(at);
            }
        }
        for (at, cue) in old.iter().enumerate() {
            if self.old[at].is_some() {
                continue;
            }
            let partner = free.get_mut(&key(cue)).and_then(VecDeque::pop_front);
            if let Some(partner) = partner {
                self.old[at] = Some(partner);
                self.new[partner] = Some(at);
            }
        }
    }
}

/// The text for a table's cell: rCommander would spell its line feeds out.
fn one_line(cue: &Cue) -> String {
    cue.text.replace('\n', " / ")
}

fn span(cue: &Cue) -> String {
    format!("{} --> {}", shown(cue.start), shown(cue.end))
}

#[cfg(test)]
#[path = "lib_tests.rs"]
mod tests;
