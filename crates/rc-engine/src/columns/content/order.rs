//! A folder sorted by a content plugin's field (`docs/plugins.md`, "How the host maps it"): every
//! file is asked in the background - at once first, the slow values after -, the panel counts
//! them ([`ContentProgress`]), and its entries are sorted once, when all have answered. Until
//! then they stay in the order they have. Another sort, another folder or another listing ends
//! the run; a listing of the same folder asks only the files that are new or changed.

use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use rc_vfs::{Entry, EntryKind, VfsPath};
use tokio::time::Instant;

use super::{
    ContentOrder, ContentProgress,
    asking::{Asker, Found},
    lane::SHOW_EVERY,
    values::sort_by_content,
};
use crate::{
    Engine, EngineEvent, Outcome, PanelChange, PanelId, SortKey, SortOrder,
    columns::PluginField,
    recover::{LockOrRecover as _, LogPanic as _},
    sort::{Names, OFF_THREAD, names_for},
};

/// How many files are looked at before the task lets others run, as one that is known costs no
/// wait of its own.
const FILES_PER_TURN: usize = 256;

/// One panel's run.
#[derive(Default)]
pub(super) struct SortRun {
    /// Counts the runs; one whose number is no longer this has been replaced.
    number: u64,
    stop: Arc<AtomicBool>,
}

/// A run's panel, number and what it asks.
struct Sorting {
    engine: Engine,
    panel: PanelId,
    number: u64,
    stop: Arc<AtomicBool>,
    path: VfsPath,
    listed: Arc<[Entry]>,
    field: PluginField,
    /// The values the panel is sorted by already.
    before: Option<Arc<ContentOrder>>,
}

impl Engine {
    /// The direction `key` starts in as its plugin says; `None` for any other key.
    pub(crate) async fn content_first(&self, key: SortKey) -> Option<bool> {
        let SortKey::Plugin(field) = key else {
            return None;
        };
        let catalogue = self.content_plugins().await;
        catalogue.find(&field).map(|(info, _)| info.descending)
    }

    /// `panel.sort` by a plugin's field, chosen in panel `id` already: the entries are sorted by
    /// the run this starts, at once when every file has answered before.
    pub(crate) fn sort_by_plugin(&self, id: PanelId) -> Outcome {
        let snapshot = {
            let state = self.state();
            state.panel(id).snapshot(id, state.active == id)
        };
        self.publish(EngineEvent::Panel {
            panel: id,
            change: PanelChange::Listing,
        });
        self.content_follow(id);
        Outcome::Panel(snapshot)
    }

    /// Panel `id` has another listing or order: the run it had ends, and with a plugin's field
    /// as its order and a listing that is complete, a new one asks what is missing. Outside a
    /// Tokio runtime nothing runs.
    pub(crate) fn content_follow(&self, id: PanelId) {
        let mut sorts = self.inner.content.sorts.lock_or_recover("content.sorts");
        let run = &mut sorts[id.index()];
        run.number += 1;
        run.stop.store(true, Ordering::Relaxed);
        let mut state = self.state();
        let panel = state.panel_mut(id);
        panel.columns.content_progress = None;
        let SortKey::Plugin(field) = panel.sort.key else {
            panel.columns.content_order = None;
            return;
        };
        let arriving =
            panel.listing.is_some() || panel.flat.as_ref().is_some_and(|flat| flat.loading);
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        if arriving {
            return;
        }
        run.stop = Arc::default();
        let sorting = Sorting {
            engine: self.clone(),
            panel: id,
            number: run.number,
            stop: Arc::clone(&run.stop),
            path: panel.path.clone(),
            listed: panel.listed(),
            field,
            before: panel
                .columns
                .content_order
                .clone()
                .filter(|order| order.field == field),
        };
        runtime.spawn(sorting.run());
    }
}

impl Sorting {
    async fn run(self) {
        let mut order = ContentOrder::new(self.field);
        let mut missing: Vec<&Entry> = Vec::new();
        for entry in self.listed.iter() {
            if entry.kind != EntryKind::File {
                continue;
            }
            match &self.before {
                Some(before) if before.knows(entry) => order.keep(entry, before),
                _ => missing.push(entry),
            }
        }
        if self.engine.on_this_machine(&self.path) && !missing.is_empty() {
            let asked = self.ask(&missing, &mut order).await;
            if !asked {
                return;
            }
        }
        self.finish(Arc::new(order)).await;
    }

    /// Every file of `missing` asked into `order`; `false` when the run was ended.
    async fn ask(&self, missing: &[&Entry], order: &mut ContentOrder) -> bool {
        let catalogue = self.engine.content_plugins().await;
        let mut asker = Asker::new(self.path.clone(), catalogue);
        let fields = [self.field];
        let total = missing.len();
        let mut done = 0;
        let mut open = missing.to_vec();
        let mut shown = Instant::now();
        for slow in [false, true] {
            for (at, entry) in std::mem::take(&mut open).into_iter().enumerate() {
                if at % FILES_PER_TURN == FILES_PER_TURN - 1 {
                    tokio::task::yield_now().await;
                }
                if self.stop.load(Ordering::Relaxed) {
                    return false;
                }
                let Ok(found) = asker
                    .ask(&self.engine, entry, &fields, slow, &self.stop)
                    .await
                else {
                    return false;
                };
                match found.into_iter().next() {
                    Some(Found::Delayed) => {
                        open.push(entry);
                        continue;
                    }
                    Some(Found::Known(value)) => order.set(entry, value),
                    // Last, as a file without a value; the next run asks it again.
                    Some(Found::Unread) => {}
                    None => order.set(entry, None),
                }
                done += 1;
                if shown.elapsed() >= SHOW_EVERY {
                    if !self.progress(ContentProgress { done, total }) {
                        return false;
                    }
                    shown = Instant::now();
                }
            }
        }
        true
    }

    /// Shows how far the run is; `false` when it was ended.
    fn progress(&self, progress: ContentProgress) -> bool {
        {
            let sorts = self
                .engine
                .inner
                .content
                .sorts
                .lock_or_recover("content.sorts");
            if sorts[self.panel.index()].number != self.number {
                return false;
            }
            let mut state = self.engine.state();
            state.panel_mut(self.panel).columns.content_progress = Some(progress);
        }
        self.engine.publish(EngineEvent::Panel {
            panel: self.panel,
            change: PanelChange::Content,
        });
        true
    }

    /// Every file has answered: the panel's entries in `order`, sorted outside the lock. An
    /// order turned round meanwhile is another run's.
    async fn finish(self, order: Arc<ContentOrder>) {
        let descending = self.engine.state().panel(self.panel).sort.descending;
        let wanted = SortOrder {
            key: SortKey::Plugin(self.field),
            descending,
        };
        let names = names_for(&self.path);
        let Some(sorted) = in_order(&self.listed, descending, names, &order).await else {
            return;
        };
        {
            let sorts = self
                .engine
                .inner
                .content
                .sorts
                .lock_or_recover("content.sorts");
            if sorts[self.panel.index()].number != self.number {
                return;
            }
            let mut state = self.engine.state();
            let panel = state.panel_mut(self.panel);
            if panel.path != self.path || panel.sort != wanted {
                return;
            }
            panel.columns.content_order = Some(order);
            panel.columns.content_progress = None;
            if Arc::ptr_eq(&panel.listed(), &self.listed) {
                let stands = sorted
                    .iter()
                    .map(|entry| &entry.name)
                    .eq(self.listed.iter().map(|entry| &entry.name));
                if !stands {
                    panel.take_order(sorted.into());
                }
            } else {
                panel.order_by_content();
            }
        }
        self.engine.publish(EngineEvent::Panel {
            panel: self.panel,
            change: PanelChange::Listing,
        });
    }
}

/// `listed` sorted by the values in `order` ([`sort_by_content`]), a long list on the blocking
/// pool; `None` when that is shutting down.
pub(crate) async fn in_order(
    listed: &Arc<[Entry]>,
    descending: bool,
    names: Names,
    order: &Arc<ContentOrder>,
) -> Option<Vec<Entry>> {
    if listed.len() < OFF_THREAD {
        return Some(sort_by_content(listed.to_vec(), descending, names, order));
    }
    let (listed, order) = (Arc::clone(listed), Arc::clone(order));
    tokio::task::spawn_blocking(move || sort_by_content(listed.to_vec(), descending, names, &order))
        .await
        .log_panic("engine.content_sort")
        .ok()
}

#[cfg(test)]
#[path = "order_tests.rs"]
mod tests;
