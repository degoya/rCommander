//! What keeps the counted folder sizes honest while a panel reads its folder again (RC-130-91).
//!
//! The same folder read again keeps what was counted and what is being counted: a folder that is
//! gone leaves the sizes, a new one joins uncounted, and a folder whose modification time is
//! another one than in the listing before loses its number ([`State::kept_sizes`]) - unless it is
//! the time the folder itself had when it was counted: on Windows a listing may show an older one
//! first and the right one later. The count asks a folder for its time before it walks it anyway;
//! reading again asks for nothing. A folder that changes while it is counted is counted once more
//! (`dir_count.rs`). A panel that shows something else, or reads by hand, ends its counts
//! ([`Counts::end`]).
//!
//! A late result never lands: each marked folder knows the call that marked it, and each set of
//! counts has a number that no other has ([`Counts::serial`]). A run finds its panel by that
//! number, so it goes along when the panels swap.

use std::{
    collections::{BTreeMap, HashMap},
    sync::Arc,
    time::SystemTime,
};

use rc_vfs::{Entry, EntryKind};
use tokio_util::sync::CancellationToken;

use crate::{DirSize, PanelId, State, flat::next_run};

/// The running folder counts of both panels, by [`PanelId::index`].
#[derive(Debug, Default)]
pub(crate) struct Counting {
    pub(crate) panels: [Counts; 2],
    /// The jobs are followed ([`super::touched`]): from the first count on.
    pub(super) following: bool,
}

/// The folders of one panel being counted.
#[derive(Debug)]
pub(crate) struct Counts {
    /// This set's number; a new one with each [`Counts::end`].
    serial: u64,
    stop: CancellationToken,
    marks: HashMap<String, Mark>,
    /// The own time of a counted folder, which its count asked for before it began.
    times: HashMap<String, SystemTime>,
}

/// One folder being counted, or waiting for it.
#[derive(Debug)]
struct Mark {
    /// The call that counts it.
    run: u64,
    /// It changed since its count began.
    changed: bool,
    /// Its own time, as [`Counts::times`] has it once the count is through.
    time: Option<SystemTime>,
}

/// One call that counts folders, one after the other.
#[derive(Debug)]
pub(super) struct Run {
    serial: u64,
    number: u64,
    pub(super) stop: CancellationToken,
}

impl Default for Counts {
    fn default() -> Self {
        Self {
            serial: next_run(),
            stop: CancellationToken::new(),
            marks: HashMap::new(),
            times: HashMap::new(),
        }
    }
}

impl Counts {
    /// Every count of the panel stops, and none of its results lands any more.
    pub(crate) fn end(&mut self) {
        self.stop.cancel();
        *self = Self::default();
    }

    /// As [`Counts::end`], for a panel that keeps the numbers it has.
    pub(super) fn stop(&mut self) {
        let times = std::mem::take(&mut self.times);
        self.end();
        self.times = times;
    }

    /// `names` are counted by the run this answers.
    pub(super) fn mark(&mut self, names: &[String]) -> Run {
        let number = next_run();
        for name in names {
            let mark = Mark {
                run: number,
                changed: false,
                time: None,
            };
            self.marks.insert(name.clone(), mark);
        }
        Run {
            serial: self.serial,
            number,
            stop: self.stop.clone(),
        }
    }

    /// The count of `name` by `run` begins: what changed before does not matter to it. `false`
    /// when the folder is not the run's any more.
    pub(super) fn begin(&mut self, name: &str, run: &Run) -> bool {
        match self.marks.get_mut(name) {
            Some(mark) if mark.run == run.number => {
                mark.changed = false;
                true
            }
            _ => false,
        }
    }

    /// `run` counts `name` as it was at `time`.
    pub(super) fn began_at(&mut self, name: &str, run: &Run, time: Option<SystemTime>) {
        if let Some(mark) = self.marks.get_mut(name)
            && mark.run == run.number
        {
            mark.time = time;
        }
    }

    /// Whether `time` is the own time `name` had when it was counted: the listing caught up with
    /// it, and the folder did not change.
    fn counted_at(&self, name: &str, time: Option<SystemTime>) -> bool {
        let own = match self.marks.get(name) {
            Some(mark) => mark.time,
            None => self.times.get(name).copied(),
        };
        own.is_some() && own == time
    }

    /// Whether `name` changed since `run` began to count it.
    pub(super) fn changed(&self, name: &str, run: &Run) -> bool {
        self.marks
            .get(name)
            .is_some_and(|mark| mark.run == run.number && mark.changed)
    }

    /// `run` is through with `name`: whether its result holds, `None` when the folder is not
    /// the run's any more.
    pub(super) fn land(&mut self, name: &str, run: &Run) -> Option<bool> {
        if self.marks.get(name)?.run != run.number {
            return None;
        }
        let mark = self.marks.remove(name)?;
        match mark.time {
            Some(time) => self.times.insert(name.to_owned(), time),
            None => self.times.remove(name),
        };
        Some(!mark.changed)
    }

    /// `name` changed while it is counted, or before its turn came.
    pub(super) fn note_change(&mut self, name: &str) {
        if let Some(mark) = self.marks.get_mut(name) {
            mark.changed = true;
        }
    }
}

impl State {
    /// The panel whose counts `run` belongs to; `None` once they ended.
    pub(super) fn counted_in(&self, run: &Run) -> Option<PanelId> {
        PanelId::BOTH
            .into_iter()
            .find(|id| self.counting.panels[id.index()].serial == run.serial)
    }

    /// The counts of panel `id` end: it shows something else, or reads by hand.
    pub(crate) fn end_counts(&mut self, id: PanelId) {
        self.counting.panels[id.index()].end();
    }

    /// What stays of panel `id`'s counted sizes when it lists its folder again as `relisted`:
    /// the folders still there whose time is the one of the listing before, or the one they were
    /// counted at. A folder being counted stays marked and is noted as changed. One pass over
    /// each listing.
    pub(crate) fn kept_sizes(
        &mut self,
        id: PanelId,
        relisted: &[Entry],
    ) -> Arc<BTreeMap<String, DirSize>> {
        let sizes = Arc::clone(&self.panel(id).dir_sizes);
        if sizes.is_empty() {
            return sizes;
        }
        let listed = self.panel(id).listed();
        let before = counted_times(&listed, &sizes);
        let now = counted_times(relisted, &sizes);
        let counts = &mut self.counting.panels[id.index()];
        let mut gone = Vec::new();
        for (name, size) in sizes.iter() {
            let time = now.get(name.as_str());
            if time.is_none() {
                counts.marks.remove(name);
                counts.times.remove(name);
                gone.push(name.as_str());
            } else if time != before.get(name.as_str())
                && !counts.counted_at(name, time.copied().flatten())
            {
                match size {
                    DirSize::Counting => counts.note_change(name),
                    DirSize::Bytes(_) => gone.push(name.as_str()),
                }
            }
        }
        // Nothing dropped: the map stays the one every copy of the state shares (RC-110-29).
        let mut kept = Arc::clone(&sizes);
        if !gone.is_empty() {
            let kept = Arc::make_mut(&mut kept);
            for name in gone {
                kept.remove(name);
            }
        }
        kept
    }
}

/// The modification times of the folders in `listed` that `sizes` names.
fn counted_times<'a>(
    listed: &'a [Entry],
    sizes: &BTreeMap<String, DirSize>,
) -> HashMap<&'a str, Option<SystemTime>> {
    listed
        .iter()
        .filter(|entry| entry.kind == EntryKind::Dir && sizes.contains_key(&entry.name))
        .map(|entry| (entry.name.as_str(), entry.modified))
        .collect()
}

#[cfg(test)]
#[path = "keep_tests.rs"]
mod tests;
