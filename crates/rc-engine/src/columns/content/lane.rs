//! The rows on screen read in the background: one lane per panel, one file after the other.
//!
//! The window hands over the rows it shows whenever they change; that call only takes them. The
//! newest screen is read, never the ones scrolled past: a file that is still on it goes on being
//! read, any other is told to stop. The first pass asks every file for what it has at once, the
//! second the slow values (`Delayed`). What arrives is shown every [`SHOW_EVERY`] at most.

use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use rc_vfs::{Entry, VfsPath};
use tokio::time::Instant;

use super::{
    ContentValues,
    asking::{Asker, Found},
};
use crate::{
    Engine, EngineEvent, PanelChange, PanelId, columns::PluginField, recover::LockOrRecover as _,
};

/// The pause between two announcements of new values.
pub(super) const SHOW_EVERY: Duration = Duration::from_millis(50);

/// The rows a panel shows and the plugin fields it shows of them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContentScreen {
    /// The panel's folder.
    pub folder: VfsPath,
    /// The entries on screen, top to bottom.
    pub files: Vec<Entry>,
    /// The fields of the columns shown, each once.
    pub fields: Vec<PluginField>,
}

/// One panel's lane.
#[derive(Default)]
pub(super) struct Lane {
    /// Counts the screens; what is read for an older one is left.
    turn: u64,
    screen: Option<Arc<ContentScreen>>,
    /// The file being read, and what tells its plugin to stop.
    reading: Option<(String, Arc<AtomicBool>)>,
    /// The number of the task that reads, while one does.
    worker: Option<u64>,
    workers: u64,
    /// The plugins' readers between two screens of one folder.
    idle: Option<Asker>,
}

impl Lane {
    /// `screen` from now on; the file being read goes on only when it is still on it.
    fn take(&mut self, screen: Option<ContentScreen>) {
        self.turn += 1;
        let screen = screen.filter(|screen| !screen.files.is_empty() && !screen.fields.is_empty());
        if let Some((name, stop)) = &self.reading {
            let stays = match (&self.screen, &screen) {
                (Some(before), Some(now)) => {
                    before.folder == now.folder && now.files.iter().any(|file| file.name == *name)
                }
                _ => false,
            };
            if !stays {
                stop.store(true, Ordering::Relaxed);
            }
        }
        if screen.is_none() {
            self.idle = None;
        }
        self.screen = screen.map(Arc::new);
    }

    /// The plugins changed: the screen is read no further, the readers are let go. The window
    /// hands the screen over again.
    pub(super) fn let_go(&mut self) {
        self.take(None);
    }
}

/// The task that reads for a lane; dropped - done or not - it leaves the lane to the next one.
struct Worker {
    engine: Engine,
    panel: PanelId,
    number: u64,
}

impl Engine {
    /// Panel `id` shows `screen`: its plugin columns are read in the background, and what was
    /// read for the screen before is left. `None`: it shows no plugin column. Returns at once;
    /// outside a Tokio runtime nothing is read.
    pub fn content_screen(&self, id: PanelId, screen: Option<ContentScreen>) {
        let mut lanes = self.inner.content.lanes.lock_or_recover("content.lanes");
        let lane = &mut lanes[id.index()];
        lane.take(screen);
        if lane.screen.is_none() || lane.worker.is_some() {
            return;
        }
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        lane.workers += 1;
        lane.worker = Some(lane.workers);
        let worker = Worker {
            engine: self.clone(),
            panel: id,
            number: lane.workers,
        };
        runtime.spawn(worker.run());
    }
}

impl Worker {
    fn lane<T>(&self, change: impl FnOnce(&mut Lane) -> T) -> T {
        let mut lanes = self
            .engine
            .inner
            .content
            .lanes
            .lock_or_recover("content.lanes");
        change(&mut lanes[self.panel.index()])
    }

    /// Reads the lane's screen, and the next one, until none is newer.
    async fn run(self) {
        let mut asker = self.lane(|lane| lane.idle.take());
        loop {
            let (turn, screen) = self.lane(|lane| (lane.turn, lane.screen.clone()));
            match screen {
                Some(screen) => self.show(turn, &screen, &mut asker).await,
                None => asker = None,
            }
            let done = self.lane(|lane| {
                lane.reading = None;
                let done = lane.turn == turn;
                if done {
                    lane.worker = None;
                    lane.idle = asker.take();
                }
                done
            });
            if done {
                return;
            }
        }
    }

    /// `screen` read and shown; returns early once `turn` is over.
    async fn show(&self, turn: u64, screen: &ContentScreen, asker: &mut Option<Asker>) {
        let engine = &self.engine;
        let catalogue = engine.content_plugins().await;
        if !engine.on_this_machine(&screen.folder) {
            return;
        }
        if !asker
            .as_ref()
            .is_some_and(|kept| kept.serves(&screen.folder, &catalogue))
        {
            *asker = Some(Asker::new(screen.folder.clone(), catalogue));
        }
        let Some(asker) = asker else {
            return;
        };
        // What is known stands at once, a value read before the rows scrolled away too.
        let mut values = ContentValues::default();
        let mut open: Vec<(&Entry, Vec<PluginField>)> = Vec::new();
        for file in &screen.files {
            let mut unread = Vec::new();
            for field in &screen.fields {
                match asker.known(engine, file, field) {
                    Some(Some(value)) => values.set(&file.name, *field, value),
                    Some(None) => {}
                    None => unread.push(*field),
                }
            }
            if !unread.is_empty() {
                open.push((file, unread));
            }
        }
        if !self.publish(turn, screen, &values) {
            return;
        }
        let mut shown = Instant::now();
        let mut new = false;
        for slow in [false, true] {
            for (file, fields) in std::mem::take(&mut open) {
                if new && shown.elapsed() >= SHOW_EVERY {
                    self.publish(turn, screen, &values);
                    (shown, new) = (Instant::now(), false);
                }
                let Some(stop) = self.begin(turn, &file.name) else {
                    return;
                };
                let Ok(found) = asker.ask(engine, file, &fields, slow, &stop).await else {
                    return;
                };
                let mut delayed = Vec::new();
                for (field, found) in fields.into_iter().zip(found) {
                    match found {
                        Found::Known(Some(value)) => {
                            values.set(&file.name, field, value);
                            new = true;
                        }
                        Found::Known(None) | Found::Unread => {}
                        Found::Delayed => delayed.push(field),
                    }
                }
                if !delayed.is_empty() {
                    open.push((file, delayed));
                }
            }
            if new {
                self.publish(turn, screen, &values);
                (shown, new) = (Instant::now(), false);
            }
        }
    }

    /// The file `name` is read next, with what tells it to stop; `None` once `turn` is over.
    fn begin(&self, turn: u64, name: &str) -> Option<Arc<AtomicBool>> {
        self.lane(|lane| {
            if lane.turn != turn {
                return None;
            }
            let stop = Arc::new(AtomicBool::new(false));
            lane.reading = Some((name.to_owned(), Arc::clone(&stop)));
            Some(stop)
        })
    }

    /// `values` into the panel while it shows the screen's folder; `false` once `turn` is over.
    fn publish(&self, turn: u64, screen: &ContentScreen, values: &ContentValues) -> bool {
        if self.lane(|lane| lane.turn) != turn {
            return false;
        }
        let changed = {
            let mut state = self.engine.state();
            let panel = state.panel_mut(self.panel);
            let changed = panel.path == screen.folder
                && panel
                    .columns
                    .content
                    .as_deref()
                    .unwrap_or(&ContentValues::default())
                    != values;
            if changed {
                panel.columns.content = Some(Arc::new(values.clone()));
            }
            changed
        };
        if changed {
            self.engine.publish(EngineEvent::Panel {
                panel: self.panel,
                change: PanelChange::Content,
            });
        }
        true
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.lane(|lane| {
            if lane.worker == Some(self.number) {
                lane.worker = None;
                lane.reading = None;
            }
        });
    }
}

#[cfg(test)]
#[path = "lane_tests.rs"]
mod tests;
