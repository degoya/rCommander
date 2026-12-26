//! A text looked for in a terminal, on its screen and in the lines above it (RC-130-88).
//!
//! [`TermSearch::refresh`] reads the terminal in steps of [`ROWS`] lines and lets its lock go
//! between them, so neither the output nor a frame waits for a long history. A line in the
//! history no longer changes: it is read once, and later output costs what it adds and the
//! screen. The matches carry their lines' lasting numbers (`session/lines.rs`), stay on their
//! text while output comes and go with the lines the history drops.
//!
//! Neither the text looked for nor what was found is in a log line or a `Debug` output here.

mod found;
mod text;

use std::{
    fmt,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

use alacritty_terminal::{
    Term,
    grid::{Dimensions as _, Scroll},
    index::Line,
};

use super::{EventProxy, Shared, TermSession, lines::signed, lock};
use found::{Found, Hit, Step, matches};
pub use text::{MAX_QUERY, SearchQuery};
use text::{Needle, Place, Unit, read_row};

/// The lines one step reads under the terminal's lock.
const ROWS: i64 = 256;

/// The steps one [`TermSearch::refresh`] takes at most: more than a full history needs.
const STEPS: usize = 64;

/// The rows at the view's top a search bar may lie over: a match shown by the search is below
/// them where the text allows.
const COVERED: i64 = 3;

/// A search in one terminal: its matches so far and which one is the current. While it lives, the
/// terminal's session counts its lines.
pub struct TermSearch {
    shared: Arc<Shared>,
    needle: Needle,
    scan: tokio::sync::Mutex<Scan>,
    found: Mutex<Found>,
    cancelled: AtomicBool,
}

/// How far the terminal was read.
struct Scan {
    epoch: u64,
    /// The first line not read yet.
    next: i64,
    /// The end of the lines read that the next one may complete to a match.
    rest: Vec<Unit>,
}

/// What a search found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SearchStatus {
    pub count: usize,
    /// Whether there are more than `count`, further up.
    pub more: bool,
    /// The current match's number, counted from 1.
    pub current: Option<usize>,
    /// The screen's row the current match begins in, while it is in the view.
    pub row: Option<usize>,
    /// Whether everything was read.
    pub complete: bool,
}

/// The part of a match in one row of the view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Mark {
    pub row: usize,
    /// The first column and the last.
    pub first: usize,
    pub last: usize,
    /// Whether it is the current match.
    pub current: bool,
}

impl TermSession {
    /// Looks for `query` in the terminal; `None` when it is empty. `before` is the search it
    /// takes the place of: its current match is where the new one begins, the end of the view
    /// otherwise. Nothing is read until [`TermSearch::refresh`].
    #[must_use]
    pub fn search(&self, query: &SearchQuery, before: Option<&TermSearch>) -> Option<TermSearch> {
        let needle = Needle::new(query)?;
        let term = self.shared.term.lock();
        let mut lines = lock(&self.shared.lines);
        lines.enter();
        let grid = term.grid();
        let view_end = lines.pushed() - signed(grid.display_offset()) + signed(grid.screen_lines());
        let from = before
            .filter(|before| Arc::ptr_eq(&before.shared, &self.shared))
            .and_then(|before| {
                let found = lock(&before.found);
                found.current().filter(|_| found.epoch() == lines.epoch())
            })
            .unwrap_or(Place {
                line: view_end,
                column: 0,
            });
        Some(TermSearch {
            shared: Arc::clone(&self.shared),
            needle,
            scan: tokio::sync::Mutex::new(Scan {
                epoch: lines.epoch(),
                next: i64::MIN,
                rest: Vec::new(),
            }),
            found: Mutex::new(Found::new(lines.epoch(), from)),
            cancelled: AtomicBool::new(false),
        })
    }
}

impl TermSearch {
    /// Reads what the terminal has that was not read yet, and its screen; whether that was
    /// everything. The first reading takes the view to the current match. For a task beside the
    /// window's: a step holds the terminal's lock for [`ROWS`] lines.
    pub async fn refresh(&self) -> bool {
        let mut scan = self.scan.lock().await;
        for _ in 0..STEPS {
            if self.cancelled.load(Ordering::Relaxed) || self.step(&mut scan) {
                return true;
            }
            tokio::task::yield_now().await;
        }
        false
    }

    /// Ends a [`Self::refresh`] that runs, at its next step: another text is looked for.
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }

    /// Reads the next lines of the history and, after the last of them, the screen; whether that
    /// was the end.
    fn step(&self, scan: &mut Scan) -> bool {
        // Each row's characters, where they end in `units` and whether the row wraps.
        let mut units = Vec::new();
        let mut rows = Vec::new();
        let (epoch, oldest, settled_rows, done) = {
            let term = self.shared.term.lock();
            let lines = lock(&self.shared.lines);
            let grid = term.grid();
            let oldest = lines.pushed() - signed(grid.history_size());
            if scan.epoch != lines.epoch() || scan.next < oldest {
                scan.epoch = lines.epoch();
                scan.next = oldest;
                scan.rest.clear();
            }
            let end = lines.pushed().min(scan.next + ROWS);
            let done = end == lines.pushed();
            let last = if done {
                end + signed(grid.screen_lines())
            } else {
                end
            };
            for number in scan.next..last {
                let wraps = read_row(
                    grid,
                    grid_line(number, lines.pushed()),
                    number,
                    &self.needle,
                    &mut units,
                );
                rows.push((units.len(), wraps));
            }
            let settled_rows = usize::try_from(end - scan.next).unwrap_or(0);
            scan.next = end;
            (lines.epoch(), oldest, settled_rows, done)
        };
        let mut from = 0;
        let mut read = |rows: &[(usize, bool)], rest: &mut Vec<Unit>| {
            let mut hits: Vec<Hit> = Vec::new();
            for (end, wraps) in rows {
                matches(&self.needle, rest, &units[from..*end], *wraps, &mut hits);
                from = *end;
            }
            hits
        };
        let (history, screen) = rows.split_at(settled_rows);
        let settled = read(history, &mut scan.rest);
        // The screen's text still changes: it is read again each time, on a copy of the rest.
        let live = done.then(|| read(screen, &mut scan.rest.clone()));
        let first = lock(&self.found).take(Step {
            epoch,
            oldest,
            next: scan.next,
            settled,
            live,
        });
        if first && !self.cancelled.load(Ordering::Relaxed) {
            self.reveal();
        }
        done
    }

    /// Makes the next match, or with `back` the one before, the current one - round the ends -
    /// and shows it.
    pub fn go(&self, back: bool) {
        lock(&self.found).go(back);
        self.reveal();
    }

    /// Scrolls the view to the current match unless it is in it, below the rows a bar covers.
    fn reveal(&self) {
        let mut term = self.shared.term.lock();
        let Some((row, _)) = self.current_row(&term) else {
            return;
        };
        let screen = signed(term.grid().screen_lines());
        if (COVERED..screen).contains(&row) {
            return;
        }
        let delta = i32::try_from(screen / 2 - row).unwrap_or(0);
        term.scroll_display(Scroll::Delta(delta));
    }

    /// The current match's row, counted from the view's top, and its place.
    fn current_row(&self, term: &Term<EventProxy>) -> Option<(i64, Place)> {
        let lines = lock(&self.shared.lines);
        let found = lock(&self.found);
        let place = found.current().filter(|_| found.epoch() == lines.epoch())?;
        let row = place.line - lines.pushed() + signed(term.grid().display_offset());
        Some((row, place))
    }

    /// What was found so far.
    #[must_use]
    pub fn status(&self) -> SearchStatus {
        let row = {
            let term = self.shared.term.lock();
            self.current_row(&term)
                .and_then(|(row, _)| usize::try_from(row).ok())
                .filter(|row| *row < term.grid().screen_lines())
        };
        let found = lock(&self.found);
        SearchStatus {
            count: found.len(),
            more: found.more(),
            current: found.index().map(|index| index + 1),
            row,
            complete: found.complete(),
        }
    }

    /// The matches in the view of `term`, the terminal this search is of, whose lock the caller
    /// holds. A match whose text has changed since it was read is left out, so nothing is marked
    /// that is not a match.
    #[must_use]
    pub fn marks(&self, term: &Term<EventProxy>) -> Vec<Mark> {
        let lines = lock(&self.shared.lines);
        let found = lock(&self.found);
        if found.epoch() != lines.epoch() {
            return Vec::new();
        }
        let grid = term.grid();
        let top = lines.pushed() - signed(grid.display_offset());
        let bottom = top + signed(grid.screen_lines());
        let oldest = lines.pushed() - signed(grid.history_size());
        let first = found.first_not(|hit| hit.end.line < top);
        let hits: Vec<Hit> = (first..)
            .map_while(|index| found.get(index))
            .take_while(|hit| hit.start.line < bottom)
            .collect();
        let Some(from) = hits.first().map(|hit| hit.start.line.max(oldest)) else {
            return Vec::new();
        };
        let mut units = Vec::new();
        for number in from..bottom {
            read_row(
                grid,
                grid_line(number, lines.pushed()),
                number,
                &self.needle,
                &mut units,
            );
        }
        let mut marks: Vec<Mark> = Vec::new();
        for hit in hits {
            let begin = units.partition_point(|unit| unit.at < hit.start);
            let text = &units[begin..];
            let same = self.needle.starts(text)
                && text[0].at == hit.start
                && text[self.needle.len() - 1].at == hit.end;
            if !same {
                continue;
            }
            let current = found.current() == Some(hit.start);
            let mut line = None;
            for unit in &text[..self.needle.len()] {
                let Ok(row) = usize::try_from(unit.at.line - top) else {
                    continue;
                };
                match marks.last_mut() {
                    Some(mark) if line == Some(unit.at.line) => mark.last = unit.last,
                    _ => marks.push(Mark {
                        row,
                        first: unit.at.column,
                        last: unit.last,
                        current,
                    }),
                }
                line = Some(unit.at.line);
            }
        }
        marks
    }
}

/// The grid's number of line `number` when the screen begins at `pushed`.
fn grid_line(number: i64, pushed: i64) -> Line {
    Line(i32::try_from(number - pushed).unwrap_or(0))
}

impl Drop for TermSearch {
    fn drop(&mut self) {
        lock(&self.shared.lines).leave();
    }
}

impl fmt::Debug for TermSearch {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_struct("TermSearch").finish_non_exhaustive()
    }
}

#[cfg(test)]
#[path = "search_tests.rs"]
mod tests;
