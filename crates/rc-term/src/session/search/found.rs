//! The matches of a search, in the order of the text, and which one is the current.

use std::collections::VecDeque;

use super::text::{Needle, Place, Unit};

/// The most matches kept in the lines above the screen; past it the oldest go and the number is
/// shown as "more than".
pub(super) const MAX_HITS: usize = 10_000;

/// One match: its first character and its last.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Hit {
    pub(super) start: Place,
    pub(super) end: Place,
}

/// Looks for `needle` in `rest` and what `units` adds, one row of the terminal; keeps in `rest`
/// what the next row may complete when the row `wraps` into it.
pub(super) fn matches(
    needle: &Needle,
    rest: &mut Vec<Unit>,
    units: &[Unit],
    wraps: bool,
    hits: &mut Vec<Hit>,
) {
    rest.extend_from_slice(units);
    let mut at = 0;
    while at + needle.len() <= rest.len() {
        if needle.starts(&rest[at..]) {
            hits.push(Hit {
                start: rest[at].at,
                end: rest[at + needle.len() - 1].at,
            });
            at += needle.len();
        } else {
            at += 1;
        }
    }
    if wraps {
        rest.drain(..at);
    } else {
        rest.clear();
    }
}

/// What one step of a search read.
pub(super) struct Step {
    pub(super) epoch: u64,
    /// The first line the history still holds.
    pub(super) oldest: i64,
    /// The first line not read yet.
    pub(super) next: i64,
    /// The new matches in the history, whose text no longer changes.
    pub(super) settled: Vec<Hit>,
    /// Every match that ends on the screen, once the whole history was read.
    pub(super) live: Option<Vec<Hit>>,
}

/// The matches found so far.
pub(super) struct Found {
    epoch: u64,
    settled: VecDeque<Hit>,
    live: Vec<Hit>,
    /// The line of the last match left out for [`MAX_HITS`], while the history holds it.
    left_out: Option<i64>,
    /// Whether everything was read once since the lines were last broken anew.
    complete: bool,
    /// Whether everything was read once at all: later matches never move the view.
    begun: bool,
    /// Where the current match begins; without one, where to look for the first.
    current: Option<Place>,
    from: Place,
    /// The current match's number from the end while its place no longer names its text.
    from_end: Option<usize>,
}

impl Found {
    /// Nothing yet; the first current match is the last one up to `from`.
    pub(super) fn new(epoch: u64, from: Place) -> Self {
        Self {
            epoch,
            settled: VecDeque::new(),
            live: Vec::new(),
            left_out: None,
            complete: false,
            begun: false,
            current: None,
            from,
            from_end: None,
        }
    }

    pub(super) fn epoch(&self) -> u64 {
        self.epoch
    }

    pub(super) fn complete(&self) -> bool {
        self.complete
    }

    /// Whether there are more than [`Self::len`].
    pub(super) fn more(&self) -> bool {
        self.left_out.is_some()
    }

    pub(super) fn current(&self) -> Option<Place> {
        self.current
    }

    pub(super) fn len(&self) -> usize {
        self.settled.len() + self.live.len()
    }

    pub(super) fn get(&self, index: usize) -> Option<Hit> {
        match index.checked_sub(self.settled.len()) {
            None => self.settled.get(index).copied(),
            Some(live) => self.live.get(live).copied(),
        }
    }

    /// The first match for which `before` does not hold, which holds for the ones before it.
    pub(super) fn first_not(&self, before: impl Fn(&Hit) -> bool) -> usize {
        let settled = self.settled.partition_point(&before);
        if settled < self.settled.len() {
            settled
        } else {
            settled + self.live.partition_point(before)
        }
    }

    /// The current match's place in the order.
    pub(super) fn index(&self) -> Option<usize> {
        let current = self.current?;
        let index = self.first_not(|hit| hit.start < current);
        (self.get(index)?.start == current).then_some(index)
    }

    /// Takes in `step`; whether it ends the first reading and gave the search a current match.
    pub(super) fn take(&mut self, step: Step) -> bool {
        if step.epoch != self.epoch {
            // The numbers name other text now: read again, and the current match is found again
            // by its number from the end, where new text comes and old text does not go.
            self.from_end = self
                .index()
                .map(|index| self.len() - index)
                .or(self.from_end);
            self.epoch = step.epoch;
            self.settled.clear();
            self.live.clear();
            self.left_out = None;
            self.complete = false;
        }
        self.settled.extend(step.settled);
        while self.settled.len() > MAX_HITS {
            self.left_out = self.settled.pop_front().map(|hit| hit.start.line);
        }
        while self
            .settled
            .front()
            .is_some_and(|hit| hit.start.line < step.oldest)
        {
            self.settled.pop_front();
        }
        self.left_out = self.left_out.filter(|line| *line >= step.oldest);
        let Some(live) = step.live else {
            self.live.retain(|hit| hit.start.line >= step.next);
            return false;
        };
        self.live = live;
        self.complete = true;
        self.settle_current();
        !std::mem::replace(&mut self.begun, true) && self.current.is_some()
    }

    /// Gives the current match its place among the matches read.
    fn settle_current(&mut self) {
        if self.len() == 0 {
            // Its place stays the one to look from, should there be a match again.
            self.from = self.current.take().unwrap_or(self.from);
            return;
        }
        let index = if let Some(from_end) = self.from_end.take() {
            self.len().saturating_sub(from_end)
        } else {
            let place = self.current.unwrap_or(self.from);
            self.first_not(|hit| hit.start <= place).saturating_sub(1)
        };
        self.current = self.get(index).map(|hit| hit.start);
    }

    /// Makes the next match, or the one before, the current one, round the ends.
    pub(super) fn go(&mut self, back: bool) {
        let len = self.len();
        let Some(last) = len.checked_sub(1) else {
            return;
        };
        let index = match (self.index(), back) {
            (Some(index), true) => index.checked_sub(1).unwrap_or(last),
            (Some(index), false) if index < last => index + 1,
            (Some(_), false) => 0,
            // Its text is gone and the search has not caught up yet.
            (None, _) => {
                let place = self.current.unwrap_or(self.from);
                let after = self.first_not(|hit| hit.start <= place);
                if back {
                    after.checked_sub(1).unwrap_or(last)
                } else {
                    after % len
                }
            }
        };
        self.current = self.get(index).map(|hit| hit.start);
        self.from_end = None;
    }
}
