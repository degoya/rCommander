//! Which text a line of the terminal is (RC-130-88). The grid numbers its lines from the
//! screen's top, so each line that scrolls off gives every other one a new number, and once the
//! history is full its length no longer says how many went. A search needs a number that stays
//! with its text: the lines that ever went into the history, plus the grid's number.
//!
//! The terminal counts the lines that scroll off in one place only: a view that is scrolled back
//! moves with them. While somebody asks for the numbers ([`Lines::enter`]), the view is therefore
//! put one line back before output is parsed and to where it belongs after it, under the same
//! lock, so no viewer sees it. Without a search the output is parsed as it always was.

use alacritty_terminal::{
    Term,
    grid::{Dimensions as _, Scroll},
    term::TermMode,
};

use super::{EventProxy, Shared, lock};
use crate::TermSize;

/// The count, kept while a search needs it.
pub(super) struct Lines {
    /// Lines the history holds at most.
    limit: usize,
    /// The searches that need the count.
    users: usize,
    /// The lines that went into the history; the number of the screen's first line.
    pushed: i64,
    /// Raised when the numbers no longer name the text they named: another width, the other
    /// screen, a cleared history, more output at once than the history holds.
    epoch: u64,
    /// How far the main screen's view was scrolled back when a full-screen program came: that
    /// grid is out of reach until the program goes.
    parked: Option<usize>,
}

impl Lines {
    pub(super) fn new(limit: usize) -> Self {
        Self {
            limit,
            users: 0,
            pushed: 0,
            epoch: 0,
            parked: None,
        }
    }

    /// The number of the screen's first line.
    pub(super) fn pushed(&self) -> i64 {
        self.pushed
    }

    /// While it is the same, a number names the same text.
    pub(super) fn epoch(&self) -> u64 {
        self.epoch
    }

    /// Counts from now on.
    pub(super) fn enter(&mut self) {
        if self.users == 0 {
            // Nothing was counted meanwhile.
            self.epoch += 1;
        }
        self.users += 1;
    }

    /// One search less; the last one ends the count.
    pub(super) fn leave(&mut self) {
        self.users = self.users.saturating_sub(1);
    }

    fn counting(&self) -> bool {
        self.users > 0 || self.parked.is_some()
    }

    /// Runs `parse` on `term` and counts the lines it moves into the history.
    fn follow(&mut self, term: &mut Term<EventProxy>, parse: impl FnOnce(&mut Term<EventProxy>)) {
        let was_alternate = alternate(term);
        let view = term.grid().display_offset();
        let history = term.grid().history_size();
        // One line back, where there is a line.
        put_view(term, 1);
        parse(term);
        let marker = term.grid().display_offset();
        let view = match (was_alternate, alternate(term)) {
            (false, false) => {
                self.count(history, marker, term.grid().history_size());
                view
            }
            (false, true) => {
                self.epoch += 1;
                self.parked = Some(view);
                return;
            }
            (true, true) => return,
            (true, false) => {
                self.epoch += 1;
                match self.parked.take() {
                    Some(view) => view,
                    // The search began in the full-screen program: this view was never moved.
                    None => return,
                }
            }
        };
        // A view at the bottom stays there; one scrolled back stays on its text.
        let view = if view == 0 || marker == 0 {
            0
        } else {
            view + marker - 1
        };
        put_view(term, view);
    }

    /// Adds what went into the history, which was `history` long and is `now` long; `marker` is
    /// where the view of one line back went.
    fn count(&mut self, history: usize, marker: usize, now: usize) {
        let moved = if history == 0 {
            // There was no line to put the view on; what is there now is new.
            (now == 0 || now < self.limit).then_some(now)
        } else if marker == 0 || marker >= self.limit {
            // Cleared, or further than the terminal counts.
            None
        } else {
            Some(marker - 1)
        };
        match moved {
            Some(moved) => self.pushed += signed(moved),
            None => self.epoch += 1,
        }
    }
}

impl Shared {
    /// Runs the parser on the terminal, every output of the program and of rCommander's own.
    pub(super) fn feed(&self, parse: impl FnOnce(&mut Term<EventProxy>)) {
        let mut term = self.term.lock();
        let mut lines = lock(&self.lines);
        if lines.counting() {
            lines.follow(&mut term, parse);
        } else {
            drop(lines);
            parse(&mut term);
        }
    }

    /// Gives the terminal a new size, which breaks its lines anew.
    pub(super) fn resize(&self, size: TermSize) {
        let mut term = self.term.lock();
        term.resize(size);
        lock(&self.lines).epoch += 1;
    }
}

/// Scrolls the view `lines` back from the bottom, as far as there are lines.
fn put_view(term: &mut Term<EventProxy>, lines: usize) {
    let grid = term.grid_mut();
    grid.scroll_display(Scroll::Bottom);
    grid.scroll_display(Scroll::Delta(i32::try_from(lines).unwrap_or(i32::MAX)));
}

fn alternate(term: &Term<EventProxy>) -> bool {
    term.mode().contains(TermMode::ALT_SCREEN)
}

/// A count of lines as a line's number.
pub(super) fn signed(count: usize) -> i64 {
    i64::try_from(count).unwrap_or(i64::MAX)
}

#[cfg(test)]
#[path = "lines_tests.rs"]
mod tests;
