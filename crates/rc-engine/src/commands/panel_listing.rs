//! A listing that runs long is shown as it arrives (RC-060-02): a server folder of 100 000
//! entries shows its first ones while the rest is still on its way.
//!
//! The backend sends its entries in batches ([`rc_vfs::Vfs::list_batches`]; SFTP one per
//! `READDIR` answer, FTP as they arrive, the local backend parts of 4096 entries (RC-110-66),
//! every other backend the whole listing at once). A listing that ends within
//! [`FIRST_SHOWN`] is shown complete, as before; a longer one is shown with what arrived by then,
//! marked as still arriving ([`crate::PanelState::listing`]), and a task of its own takes in the
//! rest (`panel_listing/follow.rs`). Like the flat view's (`flat.rs`), it shows what arrived
//! sorted in the panel's order every [`FLUSH_EVERY`](super::flat::FLUSH_EVERY) or so - less often
//! as the list grows - and once more at the end: what arrived since the last time is sorted and
//! merged into what is sorted already (RC-080-70), the whole is sorted again only when the
//! panel's order changed. For a long listing that work and the panel's next listing are done on
//! the blocking pool, and the lock only swaps the listing in (RC-120-44). The cursor stays on its
//! entry, the selection and the counted folder sizes stay. A panel that shows anything else by
//! then - another folder, a refresh, a flat view, a tab - ends the task, and with its receiver
//! gone the backend stops reading (SFTP after the block in flight, its handle closed). A listing
//! that breaks off after it was shown keeps what arrived and says why
//! ([`crate::EngineEvent::ListingFailed`]).

use std::{
    io,
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};

use rc_vfs::{Entry, Vfs, VfsError, VfsPath};
use tokio::{
    sync::mpsc::{self, Receiver, error::TryRecvError},
    task::JoinHandle,
    time::timeout,
};

use crate::recover::LogPanic as _;
use crate::{
    Engine, EngineError, SortOrder,
    flat::next_run,
    sort::{Names, merge_sorted, names_for, sort_entries},
    state::is_hidden,
};

mod follow;

/// How long a listing may run before the panel shows what has arrived.
const FIRST_SHOWN: Duration = Duration::from_millis(200);
/// Batches the backend reads ahead of the panel.
const BATCHES_AHEAD: usize = 8;

type Lister = JoinHandle<rc_vfs::Result<()>>;

/// The rest of a listing that is shown before its end.
pub(crate) struct Arriving {
    run: u64,
    /// The folder listed: for the ignore list, and the error of a listing that breaks off.
    dir: VfsPath,
    sorting: Sorting,
    receiver: Receiver<Vec<Entry>>,
    lister: Lister,
    show_hidden: bool,
}

/// What arrived of a listing, hidden entries left out unless shown. A flush of a long listing
/// takes it to the blocking pool and brings it back (RC-120-44).
#[derive(Default)]
struct Sorting {
    /// What arrived up to the last flush, sorted as `sorted_as` says.
    found: Vec<Entry>,
    sorted_as: Option<(SortOrder, Names)>,
    /// What arrived since, in the backend's order.
    fresh: Vec<Entry>,
}

/// Where the cursor goes while the listing arrives.
pub(crate) struct Placing {
    /// The folder just left, which takes the cursor once it arrives.
    pub(crate) wanted: Option<String>,
    /// The entry the listing put the cursor on; a cursor elsewhere was moved by someone.
    pub(crate) placed: Option<String>,
}

impl Engine {
    /// The entries of `path` in `sort` order: all of them, or - when the listing runs longer than
    /// [`FIRST_SHOWN`] - those that arrived by then, with the rest still arriving.
    pub(crate) async fn first_entries(
        &self,
        vfs: &Arc<dyn Vfs>,
        path: &VfsPath,
        sort: SortOrder,
        show_hidden: bool,
    ) -> Result<(Vec<Entry>, Option<Arriving>), EngineError> {
        let (sender, mut receiver) = mpsc::channel(BATCHES_AHEAD);
        let lister: Lister = tokio::spawn({
            let (vfs, dir) = (Arc::clone(vfs), path.path.clone());
            async move { vfs.list_batches(&dir, sender).await }
        });
        let started = Instant::now();
        let (mut found, mut arrived) = (Vec::new(), false);
        let complete = loop {
            let left = FIRST_SHOWN.saturating_sub(started.elapsed());
            let next = if !arrived {
                receiver.recv().await
            } else if left.is_zero() {
                match receiver.try_recv() {
                    Ok(batch) => Some(batch),
                    Err(TryRecvError::Disconnected) => None,
                    Err(TryRecvError::Empty) => break false,
                }
            } else {
                match timeout(left, receiver.recv()).await {
                    Ok(next) => next,
                    Err(_) => continue,
                }
            };
            match next {
                Some(batch) => {
                    keep(&mut found, batch, show_hidden, path);
                    arrived = true;
                }
                None => break true,
            }
        };
        if complete {
            ended(lister.await.log_panic("engine.panel_listing"), &path.path)?;
            sort_entries(&mut found, sort, names_for(path));
            return Ok((found, None));
        }
        let names = names_for(path);
        sort_entries(&mut found, sort, names);
        let shown = found.clone();
        let arriving = Arriving {
            run: next_run(),
            dir: path.clone(),
            sorting: Sorting {
                found,
                sorted_as: Some((sort, names)),
                fresh: Vec::new(),
            },
            receiver,
            lister,
            show_hidden,
        };
        Ok((shown, Some(arriving)))
    }
}

impl Arriving {
    /// The run the panel shows while the rest arrives.
    pub(crate) fn run(&self) -> u64 {
        self.run
    }
}

impl Sorting {
    /// How many entries arrived so far.
    fn arrived(&self) -> usize {
        self.found.len() + self.fresh.len()
    }

    /// Everything that arrived, in the order `order` and `names`: what came since the last time
    /// merged in, or - the panel sorted another way meanwhile - the whole sorted anew. A copy for
    /// the panel while more is to come; with `last` the entries themselves, so a complete listing
    /// is held once, not twice (RC-110-93).
    fn sorted(&mut self, order: SortOrder, names: Names, last: bool) -> Vec<Entry> {
        let (found, fresh) = (
            std::mem::take(&mut self.found),
            std::mem::take(&mut self.fresh),
        );
        self.found = if self.sorted_as == Some((order, names)) {
            merge_sorted(found, fresh, order, names)
        } else {
            let mut all = found;
            all.extend(fresh);
            sort_entries(&mut all, order, names);
            all
        };
        self.sorted_as = Some((order, names));
        if last {
            std::mem::take(&mut self.found)
        } else {
            self.found.clone()
        }
    }
}

/// `batch` of the folder `dir` added to `found`, hidden entries only when they are shown, none the
/// ignore list hides (RC-100-92). The first batch becomes `found`; the others are appended at
/// once, not entry by entry (RC-110-93).
fn keep(found: &mut Vec<Entry>, mut batch: Vec<Entry>, show_hidden: bool, dir: &VfsPath) {
    crate::ignore_list::retain_shown(dir, &mut batch);
    if !show_hidden {
        batch.retain(|entry| !is_hidden(entry));
    }
    if found.is_empty() {
        *found = batch;
    } else {
        found.append(&mut batch);
    }
}

/// The listing task's end as an engine error; a task that did not finish is an I/O error on
/// `dir`.
fn ended(
    joined: Result<rc_vfs::Result<()>, tokio::task::JoinError>,
    dir: &Path,
) -> Result<(), EngineError> {
    match joined {
        Ok(listed) => Ok(listed?),
        Err(join) => Err(VfsError::Io {
            path: dir.to_path_buf(),
            source: io::Error::other(join),
        }
        .into()),
    }
}

#[cfg(test)]
#[path = "panel_listing_tests.rs"]
mod tests;
