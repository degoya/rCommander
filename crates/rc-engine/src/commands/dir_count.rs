//! The size column's counted folders (RC-020-06): Space on a folder (`panel.select_and_size`)
//! and Alt+Shift+Enter for all of them (`panel.count_dir_content`), as in Total Commander.
//!
//! A count runs in the background, one folder after the other, and answers at once. The results
//! land in the panel's [`crate::PanelState::dir_sizes`] in batches (RC-110-63): what was counted
//! within [`SIZES_EVERY`] goes in together, with one copy of the map and one listing change, so
//! 10 000 small folders cost a copy and an event per tenth of a second, not one per folder (the
//! window holds a copy of the map, so each change copies it, and a burst of events overflows a
//! window's event buffer). A folder that takes longer is shown as soon as it is counted.
//! `panel.cancel_dir_sizes` stops the run, and what was counted but not shown yet goes with what
//! is still counting. Sorted by size, the folders take their place by what was counted as each
//! batch lands (RC-120-16, [`PanelState::order_by_sizes`]).
//!
//! The panel reading its folder again by itself - the return to the window, the watcher, a
//! terminal's prompt, a finished job - keeps the numbers and the run (RC-130-91, `keep.rs`); only
//! a folder that changed loses its number, by its own time or because a job wrote into it
//! (`touched.rs`). One that changes while it is counted is counted once more, and stays uncounted
//! when it changes again. Reading by hand (`panel.refresh`), another folder, another tab and a
//! changed ignore list drop every number and end the run.

mod keep;
mod touched;

use std::{
    sync::Arc,
    time::{Duration, SystemTime},
};

use rc_vfs::{EntryKind, VfsPath};
use tokio::time::Instant;

pub(crate) use self::keep::Counting;
use self::keep::Run;
use crate::settings::SPACE_MOVES_DOWN_KEY;
use crate::sort::names_for;
use crate::{DirSize, Engine, EngineEvent, Outcome, PanelChange, PanelId, PanelState, SortKey};

/// How long a counted folder waits at most to be shown with the ones counted after it.
pub(crate) const SIZES_EVERY: Duration = Duration::from_millis(100);

/// Folders counted and not shown yet: each name with its bytes, `None` when it could not be
/// counted.
struct Batch {
    counted: Vec<(String, Option<u64>)>,
    shown: Instant,
}

impl Batch {
    fn new() -> Self {
        Self {
            counted: Vec::new(),
            shown: Instant::now(),
        }
    }

    /// When what waits is to be shown.
    fn due(&self) -> Instant {
        self.shown + SIZES_EVERY
    }
}

impl Engine {
    /// `panel.select_and_size`: the cursor entry's selection flips and the cursor moves down,
    /// as Insert does, or stays with `selection.space_moves_down` off; a folder under the cursor
    /// is counted too.
    pub(crate) async fn select_and_size(&self, panel: Option<PanelId>) -> Outcome {
        let id = self.resolve(panel);
        let folder = self
            .state()
            .panel(id)
            .cursor_entry()
            .filter(|entry| entry.kind == EntryKind::Dir)
            .map(|entry| entry.name.clone());
        let down = self.setting_on(SPACE_MOVES_DOWN_KEY).await;
        let outcome = self.flip_cursor_selection(Some(id), down);
        if let Some(name) = folder {
            self.count_folders(id, vec![name]);
        }
        outcome
    }

    /// `panel.count_dir_content`: every folder of the panel not counted yet.
    pub(crate) fn count_dir_content(&self, panel: Option<PanelId>) -> Outcome {
        let id = self.resolve(panel);
        let names = {
            let state = self.state();
            let panel = state.panel(id);
            panel
                .entries
                .iter()
                .filter(|entry| entry.kind == EntryKind::Dir)
                .filter(|entry| !panel.dir_sizes.contains_key(&entry.name))
                .map(|entry| entry.name.clone())
                .collect()
        };
        self.count_folders(id, names);
        Outcome::Panel(self.snapshot(Some(id)))
    }

    /// `panel.cancel_dir_sizes`: the running counts stop; what was counted stays.
    pub(crate) fn cancel_dir_sizes(&self, panel: Option<PanelId>) -> Outcome {
        let id = self.resolve(panel);
        {
            let mut state = self.state();
            state.counting.panels[id.index()].stop();
            let sizes = &mut state.panel_mut(id).dir_sizes;
            // Nothing counting: the map stays the one every copy of the state shares.
            if sizes.values().any(|size| *size == DirSize::Counting) {
                Arc::make_mut(sizes).retain(|_, size| *size != DirSize::Counting);
            }
        }
        self.announce_sizes(id);
        Outcome::Panel(self.snapshot(Some(id)))
    }

    /// Every counted size of panel `id` goes, and what is being counted stops: the panel is read
    /// by hand, or the numbers no longer say what a count would say now.
    pub(crate) fn forget_sizes(&self, id: PanelId) {
        let had = {
            let mut state = self.state();
            state.end_counts(id);
            !std::mem::take(&mut state.panel_mut(id).dir_sizes).is_empty()
        };
        if had {
            self.announce_sizes(id);
        }
    }

    /// Marks `names` as being counted and counts them, one after the other, off this call.
    fn count_folders(&self, id: PanelId, names: Vec<String>) {
        let dir = self.state().panel(id).path.clone();
        // Looked up before anything is marked: nobody would take the mark off again.
        let Ok(vfs) = self.vfs(&dir) else {
            return;
        };
        // Before the first folder is looked into: no job's end is missed.
        self.follow_jobs();
        let (names, run) = {
            let mut state = self.state();
            if state.panel(id).path != dir {
                return;
            }
            let sizes = &mut state.panel_mut(id).dir_sizes;
            let fresh: Vec<String> = names
                .into_iter()
                .filter(|name| sizes.get(name) != Some(&DirSize::Counting))
                .collect();
            if fresh.is_empty() {
                return;
            }
            let sizes = Arc::make_mut(sizes);
            for name in &fresh {
                sizes.insert(name.clone(), DirSize::Counting);
            }
            let run = state.counting.panels[id.index()].mark(&fresh);
            (fresh, run)
        };
        self.announce_sizes(id);
        let engine = self.clone();
        // What the ignore list hides is not counted (RC-100-92).
        let skip = crate::ignore_list::skip_on(dir.backend.clone());
        tokio::spawn(async move {
            let mut batch = Batch::new();
            for name in names {
                let path = dir.path.join(&name);
                // Once more when the folder changed meanwhile, no third time.
                for last in [false, true] {
                    match engine.begin_count(&run, &name) {
                        None => return,
                        // Gone from the listing before its turn.
                        Some(false) => break,
                        Some(true) => {}
                    }
                    let counting = async {
                        // The folder's own time, which the listing may show only later.
                        let start = vfs.stat(&path).await?;
                        engine.began_at(&run, &name, start.modified);
                        match &skip {
                            Some(skip) => rc_ops::dir_size_from(&*vfs, &path, &start, skip).await,
                            None => {
                                rc_ops::dir_size_from(&*vfs, &path, &start, &|_, _| false).await
                            }
                        }
                    };
                    tokio::pin!(counting);
                    let counted = loop {
                        let (due, waiting) = (batch.due(), !batch.counted.is_empty());
                        tokio::select! {
                            () = run.stop.cancelled() => return,
                            counted = &mut counting => break counted,
                            // A long count does not hold back what was counted before it.
                            () = tokio::time::sleep_until(due), if waiting => {
                                if !engine.show_sizes(&run, &dir, &mut batch) {
                                    return;
                                }
                            }
                        }
                    };
                    if !last && engine.changed_meanwhile(&run, &name) {
                        continue;
                    }
                    let bytes = counted.ok().map(|usage| usage.bytes);
                    batch.counted.push((name.clone(), bytes));
                    break;
                }
                if Instant::now() >= batch.due() && !engine.show_sizes(&run, &dir, &mut batch) {
                    return;
                }
            }
            engine.show_sizes(&run, &dir, &mut batch);
        });
    }

    /// `run` begins to count `name`: whether the folder is still its to count, `None` once the
    /// run has ended.
    fn begin_count(&self, run: &Run, name: &str) -> Option<bool> {
        let mut state = self.state();
        let id = state.counted_in(run)?;
        Some(state.counting.panels[id.index()].begin(name, run))
    }

    /// `run` counts `name` as it was at `time`, its own time.
    fn began_at(&self, run: &Run, name: &str, time: Option<SystemTime>) {
        let mut state = self.state();
        if let Some(id) = state.counted_in(run) {
            state.counting.panels[id.index()].began_at(name, run, time);
        }
    }

    /// Whether `name` changed since `run` began to count it.
    fn changed_meanwhile(&self, run: &Run, name: &str) -> bool {
        let state = self.state();
        state
            .counted_in(run)
            .is_some_and(|id| state.counting.panels[id.index()].changed(name, run))
    }

    /// Puts what `batch` counted into the sizes of the panel `run` counts for, with one copy of
    /// the map and one listing change. A folder that is gone from the listing, or that somebody
    /// counts anew by now, is left out; one that changed goes back to uncounted. `false` once the
    /// run has ended.
    fn show_sizes(&self, run: &Run, dir: &VfsPath, batch: &mut Batch) -> bool {
        let counted = std::mem::take(&mut batch.counted);
        batch.shown = Instant::now();
        if counted.is_empty() {
            return true;
        }
        let id = {
            let mut state = self.state();
            let Some(id) = state.counted_in(run) else {
                return false;
            };
            if state.panel(id).path != *dir {
                return false;
            }
            let counts = &mut state.counting.panels[id.index()];
            let landed: Vec<(String, Option<u64>)> = counted
                .into_iter()
                .filter_map(|(name, bytes)| {
                    let holds = counts.land(&name, run)?;
                    Some((name, bytes.filter(|_| holds)))
                })
                .collect();
            if landed.is_empty() {
                return true;
            }
            let panel = state.panel_mut(id);
            let sizes = Arc::make_mut(&mut panel.dir_sizes);
            for (name, bytes) in landed {
                match bytes {
                    Some(bytes) => {
                        if let Some(size) = sizes.get_mut(&name) {
                            *size = DirSize::Bytes(bytes);
                        }
                    }
                    None => {
                        sizes.remove(&name);
                    }
                }
            }
            panel.order_by_sizes();
            id
        };
        self.announce_sizes(id);
        true
    }

    fn announce_sizes(&self, id: PanelId) {
        self.publish(EngineEvent::Panel {
            panel: id,
            change: PanelChange::Listing,
        });
    }
}

impl PanelState {
    /// With the key [`SortKey::Size`], the folders sorted by what was counted of them (RC-120-16),
    /// the quick filter and the cursor's entry kept; anything else stays as it is, and so do
    /// folders kept in name order (`sort.folders_by_name`, RC-130-70).
    pub(crate) fn order_by_sizes(&mut self) {
        if self.sort.key != SortKey::Size
            || self.dir_sizes.is_empty()
            || names_for(&self.path).folders_by_name
        {
            return;
        }
        let sizes = Arc::clone(&self.dir_sizes);
        let counted = |name: &str| match sizes.get(name) {
            Some(DirSize::Bytes(bytes)) => Some(*bytes),
            Some(DirSize::Counting) | None => None,
        };
        let Some(sorted) = crate::sort::dirs_by_size(&self.listed(), self.sort.descending, counted)
        else {
            return;
        };
        let at = self.cursor_entry().map(|entry| entry.name.clone());
        self.relist(sorted.into());
        self.cursor = at.and_then(|name| self.index_of(&name)).unwrap_or(0);
    }
}

#[cfg(test)]
#[path = "dir_count_tests.rs"]
mod tests;
