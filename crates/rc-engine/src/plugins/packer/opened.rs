//! One archive a packer opened, as the archive backend reads it: its listing, one entry into the
//! stream of its reader, a walk of many into theirs.

use std::{
    io,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use async_trait::async_trait;
use rc_plugin_host::{EntrySinks, PackerSession, SinkWriter};
use rc_vfs::{PluginArchive, PluginEntry, PluginEntryOut, PluginEntryOuts, VfsError};

use super::{listed, vfs_error};

/// One archive a packer opened.
pub(super) struct Opened {
    pub(super) session: PackerSession,
    pub(super) path: PathBuf,
    pub(super) with_password: bool,
}

#[async_trait]
impl PluginArchive for Opened {
    async fn list(&mut self) -> Result<Vec<PluginEntry>, VfsError> {
        match Box::pin(self.session.list()).await {
            Ok(batch) => Ok(batch.into_iter().map(listed).collect()),
            Err(failure) => Err(vfs_error(&failure, &self.path, self.with_password)),
        }
    }

    async fn extract(&mut self, index: u64, out: PluginEntryOut) -> Result<(), VfsError> {
        let sinks = Box::new(Stream {
            out,
            stop: self.session.cancellation(),
        });
        let extracted = Box::pin(self.session.extract(&[index], sinks)).await;
        let failed = match extracted {
            Ok(failed) => failed.into_iter().next().map(|(_, failure)| failure),
            Err(failure) => Some(failure),
        };
        match failed {
            None => Ok(()),
            Some(failure) => Err(vfs_error(&failure, &self.path, self.with_password)),
        }
    }

    fn sequential(&self) -> bool {
        self.session.info().sequential
    }

    async fn extract_run(
        &mut self,
        indices: &[u64],
        outs: Box<dyn PluginEntryOuts>,
    ) -> Result<(), VfsError> {
        let sinks = Box::new(RunSinks {
            outs,
            stop: self.session.cancellation(),
        });
        // An entry that failed was told to its reader (`discard`).
        match Box::pin(self.session.extract(indices, sinks)).await {
            Ok(_) => Ok(()),
            Err(failure) => Err(vfs_error(&failure, &self.path, self.with_password)),
        }
    }
}

/// The sinks of one walk through a sequential archive.
struct RunSinks {
    outs: Box<dyn PluginEntryOuts>,
    stop: Arc<AtomicBool>,
}

#[async_trait]
impl EntrySinks for RunSinks {
    async fn open(&mut self, index: u64, size: u64) -> io::Result<Box<dyn SinkWriter>> {
        let out = self.outs.open(index, size).await?;
        Ok(Box::new(StreamSink {
            out,
            stop: Arc::clone(&self.stop),
        }))
    }

    async fn finish(&mut self, index: u64) -> io::Result<()> {
        self.outs.finish(index).await;
        Ok(())
    }

    async fn discard(&mut self, index: u64) {
        self.outs.discard(index).await;
    }
}

/// The sinks of one read: the one entry asked for goes into the stream its reader holds.
struct Stream {
    out: PluginEntryOut,
    /// The session's flag: raised when the reader is gone, so the plugin stops unpacking.
    stop: Arc<AtomicBool>,
}

#[async_trait]
impl EntrySinks for Stream {
    async fn open(&mut self, _index: u64, _size: u64) -> io::Result<Box<dyn SinkWriter>> {
        Ok(Box::new(StreamSink {
            out: self.out.clone(),
            stop: Arc::clone(&self.stop),
        }))
    }

    // A stream is in place once its last byte went out; what failed is the read's error.
    async fn finish(&mut self, _index: u64) -> io::Result<()> {
        Ok(())
    }

    async fn discard(&mut self, _index: u64) {}
}

struct StreamSink {
    out: PluginEntryOut,
    stop: Arc<AtomicBool>,
}

#[async_trait]
impl SinkWriter for StreamSink {
    async fn write_at(&mut self, offset: u64, bytes: &[u8]) -> io::Result<()> {
        let written = self.out.write_at(offset, bytes).await;
        if matches!(&written, Err(error) if error.kind() == io::ErrorKind::BrokenPipe) {
            self.stop.store(true, Ordering::Relaxed);
        }
        written
    }
}
