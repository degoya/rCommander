//! Reading a sequential archive in one walk (RC-120-40): a format whose entries unpack only in
//! their own order would be walked from its start for every single entry. A job that is going to
//! read many says so ([`ArchiveFs::expect_reads`]); the first of those reads starts one
//! `extract_run` over all that are left, and each following read takes its entry from it.
//!
//! The walk and its reader go in step: the plugin's request for the next entry's target waits
//! until somebody reads that entry, an entry skipped (a conflict answered with "skip") is
//! unpacked into nothing. A walk nobody asks for [`PATIENCE`] ends - a question on the screen
//! must not hold the plugin, which other archives may be waiting for - and the next read starts
//! another. A plugin that takes the entries in another order than asked loses the walk, and the
//! entries are read one by one as those of any other archive.

use std::{io, path::PathBuf, time::Duration};

use async_trait::async_trait;
use tokio::sync::{mpsc, oneshot};

use super::{PluginEntryOut, PluginEntryOuts, PluginFormat};
use crate::VfsError;
use crate::archive::{
    ArchiveFs,
    cache::Stamp,
    pipe::{self, PipeReader},
};
use crate::recover::LockOrRecover as _;

/// How long a walk waits for the next reader.
const PATIENCE: Duration = Duration::from_secs(2);

/// A read asking the walk for its entry.
struct Ask {
    index: u64,
    reply: oneshot::Sender<PipeReader>,
}

/// The reader's end of a walk; the walk ends once it is dropped.
pub(in crate::archive) struct Run {
    stamp: Stamp,
    asks: mpsc::Sender<Ask>,
}

impl Run {
    /// The entry at `index`, once the walk reached it; `None` when it will not.
    async fn entry(&self, index: u64) -> Option<PipeReader> {
        let (reply, answered) = oneshot::channel();
        self.asks.send(Ask { index, reply }).await.ok()?;
        answered.await.ok()
    }
}

/// Whether the reader's end of a walk is still there.
#[derive(Clone)]
pub(super) struct Offers(mpsc::WeakSender<Ask>);

impl Offers {
    /// Whether somebody may still read an entry of the walk.
    pub(super) fn wanted(&self) -> bool {
        self.0.upgrade().is_some()
    }
}

/// The entries' targets of one walk.
struct Walk {
    asks: mpsc::Receiver<Ask>,
    /// An ask for an entry the walk has not reached.
    waiting: Option<Ask>,
    offers: Offers,
    /// The entry being written, until it is finished or failed.
    current: Option<PluginEntryOut>,
}

impl Walk {
    /// No more entries of this walk are read: whoever asked learns it now.
    fn end(&mut self) -> io::Error {
        self.asks.close();
        while self.asks.try_recv().is_ok() {}
        self.waiting = None;
        io::Error::new(io::ErrorKind::BrokenPipe, "the walk of the archive is over")
    }
}

#[async_trait]
impl PluginEntryOuts for Walk {
    async fn open(&mut self, index: u64, size: u64) -> io::Result<PluginEntryOut> {
        let ask = match self.waiting.take() {
            Some(ask) => ask,
            None => match tokio::time::timeout(PATIENCE, self.asks.recv()).await {
                Ok(Some(ask)) => ask,
                _ => return Err(self.end()),
            },
        };
        let offers = Some(self.offers.clone());
        if ask.index > index {
            // The job left this one out.
            self.waiting = Some(ask);
            return Ok(PluginEntryOut::of(None, size, offers));
        }
        if ask.index < index {
            drop(ask);
            return Err(self.end());
        }
        let (writer, reader) = pipe::pair(size);
        // A reader that is gone already: the entry goes nowhere.
        let writer = ask.reply.send(reader).is_ok().then_some(writer);
        let out = PluginEntryOut::of(writer, size, offers);
        self.current = Some(out.clone());
        Ok(out)
    }

    async fn finish(&mut self, _index: u64) {
        self.current = None;
    }

    async fn discard(&mut self, _index: u64) {
        if let Some(out) = self.current.take() {
            out.fail(VfsError::ArchiveDamaged {
                path: PathBuf::new(),
                reason: "the archive's plugin could not unpack this entry".to_owned(),
            })
            .await;
        }
    }
}

impl ArchiveFs {
    /// Says which entries of a plugin's archive are going to be read, in the archive's order: a
    /// sequential one is then walked once for all of them. Any other archive takes no notice.
    pub fn expect_reads(&self, mut indices: Vec<u64>) {
        indices.sort_unstable();
        indices.dedup();
        *self.plugin.expected.lock_or_recover("archive.expected") = indices;
    }

    /// Ends the walk under way, if there is one; the next expected read starts another.
    pub(super) async fn plugin_end_run(&self) {
        *self.plugin.run.lock().await = None;
    }

    /// The entry at `index` out of the walk under way, or out of a new one over it and the
    /// expected reads behind it; `None`: read it by itself.
    pub(super) async fn plugin_from_run(
        &self,
        format: PluginFormat,
        stamp: Stamp,
        index: u64,
    ) -> Option<PipeReader> {
        let desk = &self.plugin;
        let mut running = desk.run.lock().await;
        if let Some(run) = running.as_ref().filter(|run| run.stamp == stamp)
            && let Some(reader) = run.entry(index).await
        {
            return Some(reader);
        }
        *running = None;
        let left: Vec<u64> = {
            let expected = desk.expected.lock_or_recover("archive.expected");
            let from = expected.partition_point(|at| *at < index);
            expected.get(from..).unwrap_or_default().to_vec()
        };
        if left.len() < 2 || left.first() != Some(&index) {
            return None;
        }
        let mut opened = self.plugin_opened(format, stamp).await.ok()?;
        let place = desk.place();
        if !opened.sequential() {
            desk.expected.lock_or_recover("archive.expected").clear();
            place.park(stamp, opened).await;
            return None;
        }
        let (asks, asked) = mpsc::channel(1);
        let walk = Box::new(Walk {
            asks: asked,
            waiting: None,
            offers: Offers(asks.downgrade()),
            current: None,
        });
        let archive = self.archive.clone();
        tokio::spawn(async move {
            match opened.extract_run(&left, walk).await {
                Ok(()) => place.park(stamp, opened).await,
                Err(error) => tracing::debug!(
                    archive = %archive.display(),
                    code = error.code(),
                    "a walk through an archive ended early"
                ),
            }
        });
        let run = Run { stamp, asks };
        if let Some(reader) = run.entry(index).await {
            *running = Some(run);
            return Some(reader);
        }
        // Not in the order asked, or not at all: one by one from here on.
        desk.expected.lock_or_recover("archive.expected").clear();
        None
    }
}

#[cfg(test)]
#[path = "run_tests.rs"]
mod tests;
