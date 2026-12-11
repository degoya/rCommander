//! The task that takes in the rest of a listing shown before its end, and its flushes
//! (RC-060-02, RC-080-70). A flush of a long listing does its work off the async workers
//! (RC-120-44): what arrived is sorted and merged in, and the panel's next listing is built -
//! through the quick filter, by comments or counted sizes - on the blocking pool, from a copy of
//! the panel taken under the lock. Under the lock again the panel only takes the prepared listing
//! in; the selection, the counted folder sizes, the archive and the rest of the panel stay as
//! they are by then, and the cursor is placed. What the panel showed before is freed off the
//! workers too.

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use rc_vfs::Entry;
use tokio::time::timeout;

use super::{Arriving, Placing, ended, keep};
use crate::commands::flat::{ENTRIES_PER_MS, FLUSH_EVERY};
use crate::recover::LogPanic as _;
use crate::{
    Engine, EngineEvent, PanelChange, PanelId, PanelState, SortKey, SortOrder,
    sort::{OFF_THREAD, names_for, sorted_copy},
};

impl Arriving {
    /// Takes in the rest of the listing for panel `panel`, in a task of its own.
    pub(crate) fn follow(self, engine: Engine, panel: PanelId, placing: Placing) {
        let follower = Follower {
            engine,
            panel,
            arriving: self,
            placing,
            last_flush: Instant::now(),
            dirty: false,
        };
        tokio::spawn(follower.run());
    }
}

/// The task that takes in the rest of one listing.
struct Follower {
    engine: Engine,
    panel: PanelId,
    arriving: Arriving,
    placing: Placing,
    last_flush: Instant,
    /// Entries arrived since the last flush.
    dirty: bool,
}

/// What the lock found when a flush came to swap its listing in.
enum Swapped {
    /// The panel no longer shows this run; what was prepared, to be freed.
    Gone(Option<PanelState>),
    /// Ordered or filtered another way while the listing was prepared: what was prepared, and
    /// the panel's order by now.
    Changed(PanelState, SortOrder),
    /// Shown; what the panel showed before, to be freed.
    Shown(Option<PanelState>),
}

impl Follower {
    async fn run(mut self) {
        loop {
            match timeout(FLUSH_EVERY, self.arriving.receiver.recv()).await {
                Ok(Some(batch)) => {
                    let shown = self.arriving.show_hidden;
                    let arriving = &mut self.arriving;
                    keep(&mut arriving.sorting.fresh, batch, shown, &arriving.dir);
                    self.dirty = true;
                }
                Ok(None) => break,
                // Nothing new: whether the panel still waits for it is asked all the same.
                Err(_) => {}
            }
            let still = if self.dirty && self.due() {
                self.flush(false).await
            } else {
                self.shown()
            };
            // Returning drops the receiver: the backend stops reading.
            if !still {
                return;
            }
        }
        let failed = ended((&mut self.arriving.lister).await, &self.arriving.dir.path).err();
        if self.flush(true).await
            && let Some(error) = failed
        {
            self.engine.publish(EngineEvent::ListingFailed {
                panel: self.panel,
                code: error.code().to_owned(),
            });
        }
    }

    /// Whether it is time to show what arrived: every [`FLUSH_EVERY`], less often for a long list.
    fn due(&self) -> bool {
        let arrived = self.arriving.sorting.arrived();
        let every = FLUSH_EVERY.max(Duration::from_millis((arrived / ENTRIES_PER_MS) as u64));
        self.last_flush.elapsed() >= every
    }

    fn shows_run(&self, panel: &PanelState) -> bool {
        panel.listing == Some(self.arriving.run)
    }

    fn shown(&self) -> bool {
        let state = self.engine.state();
        self.shows_run(state.panel(self.panel))
    }

    /// What arrived, sorted in the panel's order, into the panel - with `done`, as the complete
    /// listing. `false` when the panel no longer shows this run. The next flush is due counted
    /// from the end of this one: a sort slower than the interval (a long list in a debug build)
    /// would otherwise run the flushes back to back, one block apart.
    async fn flush(&mut self, done: bool) -> bool {
        loop {
            let before = {
                let state = self.engine.state();
                let panel = state.panel(self.panel);
                if !self.shows_run(panel) {
                    return false;
                }
                self.dirty.then(|| panel.clone())
            };
            let prepared = match before {
                Some(before) => match self.prepare(before, done).await {
                    Some(prepared) => Some(prepared),
                    None => return false,
                },
                None => None,
            };
            let swapped = {
                let mut state = self.engine.state();
                let panel = state.panel_mut(self.panel);
                if !self.shows_run(panel) {
                    Swapped::Gone(prepared)
                } else {
                    match prepared {
                        Some(prepared) if !fits(panel, &prepared) => {
                            Swapped::Changed(prepared, panel.sort)
                        }
                        Some(prepared) => {
                            let run = (!done).then_some(self.arriving.run);
                            let old = swap_in(panel, prepared, run, &mut self.placing);
                            Swapped::Shown(Some(old))
                        }
                        None => {
                            if done {
                                panel.listing = None;
                            }
                            Swapped::Shown(None)
                        }
                    }
                }
            };
            match swapped {
                Swapped::Gone(prepared) => {
                    if let Some(prepared) = prepared {
                        dispose(prepared);
                    }
                    return false;
                }
                // The last flush waits, with the entries it took given back.
                Swapped::Changed(prepared, order) if done => {
                    if !self.give_back(prepared, order).await {
                        return false;
                    }
                    continue;
                }
                // The next flush has it.
                Swapped::Changed(prepared, _) => {
                    dispose(prepared);
                    self.last_flush = Instant::now();
                    return true;
                }
                Swapped::Shown(old) => {
                    if let Some(old) = old {
                        dispose(old);
                    }
                }
            }
            self.dirty = false;
            self.engine.publish(EngineEvent::Panel {
                panel: self.panel,
                change: PanelChange::Listing,
            });
            self.last_flush = Instant::now();
            return true;
        }
    }

    /// Everything that arrived, sorted in the order of `before` - a copy of the panel - and made
    /// its next listing ([`grown`]): on the blocking pool for a long listing, in place for a
    /// short one, where a blocking task costs more than the work (RC-120-28's
    /// [`OFF_THREAD`]). `None` when the runtime shut down under it.
    async fn prepare(&mut self, before: PanelState, done: bool) -> Option<PanelState> {
        let mut sorting = std::mem::take(&mut self.arriving.sorting);
        let long = sorting.arrived() >= OFF_THREAD;
        let work = move || {
            let entries = sorting.sorted(before.sort, names_for(&before.path), done);
            (sorting, grown(before, entries))
        };
        let (sorting, prepared) = if long {
            match tokio::task::spawn_blocking(work)
                .await
                .log_panic("engine.panel_listing")
            {
                Ok(prepared) => prepared,
                // A panic goes on here, as it would have in place.
                Err(error) if error.is_panic() => std::panic::resume_unwind(error.into_panic()),
                Err(_) => return None,
            }
        } else {
            work()
        };
        self.arriving.sorting = sorting;
        Some(prepared)
    }

    /// The entries `prepared` took in the last flush, back in `order` for its next try. The
    /// copy is made off the workers when long; it is the one case of two copies at once, and
    /// only when the panel's order or filter changed while the last flush was prepared.
    async fn give_back(&mut self, prepared: PanelState, order: SortOrder) -> bool {
        let names = names_for(&prepared.path);
        let listed = prepared.listed();
        dispose(prepared);
        match sorted_copy(listed, order, names).await {
            Ok(found) => {
                self.arriving.sorting.found = found;
                self.arriving.sorting.sorted_as = Some((order, names));
                true
            }
            Err(_) => false,
        }
    }
}

/// The panel's next listing, built from `before` - a copy of the panel - and `entries`, all that
/// arrived, in its order: through its quick filter, by its comments or counted folder sizes when
/// it sorts by them. Only the listing is taken from it ([`swap_in`]).
pub(super) fn grown(before: PanelState, entries: Vec<Entry>) -> PanelState {
    let mut next = before.next(
        before.path.clone(),
        entries,
        before.sort,
        before.show_hidden,
    );
    next.dir_sizes = before.dir_sizes;
    next.order_by_sizes();
    next
}

/// Whether `prepared`, built from an earlier copy of `panel`, is still in `panel`'s order and
/// through its filters: the same sort, quick filter and file filter, and while it sorts by
/// comments, the same comments.
pub(super) fn fits(panel: &PanelState, prepared: &PanelState) -> bool {
    let same_comments = match (&panel.columns.comments, &prepared.columns.comments) {
        (Some(now), Some(then)) => Arc::ptr_eq(now, then),
        (now, then) => now.is_none() && then.is_none(),
    };
    panel.sort == prepared.sort
        && panel.filter.pattern == prepared.filter.pattern
        && panel.filter.files == prepared.filter.files
        && (panel.sort.key != SortKey::Comment || same_comments)
}

/// `panel` with the listing of `prepared` ([`grown`], which [`fits`] it), still arriving under
/// `run`; everything else of the panel stays - the selection, the counted folders, the archive,
/// the comments, the git marks. Folders counted while the listing was prepared order it again.
/// The cursor stays on its entry; while nobody moved it, it goes to the folder just left once
/// that arrived, else to the top. Returns what the panel showed before, to be freed off the lock.
pub(super) fn swap_in(
    panel: &mut PanelState,
    mut prepared: PanelState,
    run: Option<u64>,
    placing: &mut Placing,
) -> PanelState {
    let cursor = panel.cursor_entry().map(|entry| entry.name.clone());
    let untouched = cursor == placing.placed;
    std::mem::swap(&mut panel.entries, &mut prepared.entries);
    std::mem::swap(&mut panel.filter, &mut prepared.filter);
    // The text and the file filter are the same; the last text set is the panel's.
    std::mem::swap(&mut panel.filter.last, &mut prepared.filter.last);
    if !Arc::ptr_eq(&panel.dir_sizes, &prepared.dir_sizes) {
        panel.order_by_sizes();
    }
    panel.listing = run;
    panel.cursor = if untouched {
        placing
            .wanted
            .as_deref()
            .and_then(|name| panel.index_of(name))
            .unwrap_or(0)
    } else {
        cursor.and_then(|name| panel.index_of(&name)).unwrap_or(0)
    };
    placing.placed = panel.cursor_entry().map(|entry| entry.name.clone());
    prepared
}

/// `state` freed where a long listing holds no async worker meanwhile.
fn dispose(state: PanelState) {
    if state.listed().len() >= OFF_THREAD {
        drop(tokio::task::spawn_blocking(move || drop(state)));
    }
}
