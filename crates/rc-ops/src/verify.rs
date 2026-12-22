//! "Verify after copy": the target read back and its BLAKE3 checksum held against the
//! source's, which the copy computed on the way. A move checks at least the size before it
//! removes its source (RC-060-05): the target's against the bytes written, and where those are
//! not the size the job saw, against the source as it is now - a stream that ended early without
//! an error never costs the source (RC-080-37). A link whose backend states the link's own size
//! is the exception: there is no size of its target to hold the stream against. A copy whose
//! source ended early keeps what it has and is listed ([`Runner::note_short`], RC-120-95).

use std::path::Path;

use rc_vfs::EntryKind;
use tokio::io::{AsyncRead, AsyncReadExt};

use crate::{
    Failure, OpsError,
    runner::{Runner, Step},
    walk::Item,
};

impl Runner {
    /// The checks a complete copy of `item` at `dest` of `bytes` bytes passes before it counts:
    /// the checksum when the job verifies; when it moves, the size on the target, and the
    /// source's size where `bytes` is not the one the job saw.
    pub(crate) async fn check_copy(
        &mut self,
        item: &Item,
        dest: &Path,
        expected: &blake3::Hash,
        bytes: u64,
    ) -> Result<(), Step> {
        if self.options.verify {
            self.verify(dest, expected).await?;
        }
        if !self.moving {
            self.note_short(item, bytes).await;
            return Ok(());
        }
        if self.dst.stat(dest).await?.size != bytes {
            return Err(OpsError::VerifyFailed {
                path: dest.to_path_buf(),
            }
            .into());
        }
        // A source that changed since it was listed may hold what was read; any other is short.
        if bytes != item.entry.size {
            let now = self.src.stat(&item.path).await?;
            // A link looked at again may still carry its own size, not its target's (an FTP
            // server's `LIST` and `MLST` facts, RC-110-26): that says nothing about the stream.
            let own_size = matches!(now.kind, EntryKind::Symlink { .. });
            if !own_size && now.size != bytes {
                return Err(OpsError::VerifyFailed {
                    path: item.path.clone(),
                }
                .into());
            }
        }
        Ok(())
    }

    /// A copy of `bytes` bytes whose source stated more and still does is listed (`source_short`,
    /// RC-120-95): the stream ended early without an error. The copy stands - a file that states
    /// a size it never gives (Linux' `/sys`) is copied as far as it reads.
    async fn note_short(&mut self, item: &Item, bytes: u64) {
        if bytes >= item.entry.size {
            return;
        }
        let Ok(now) = self.src.stat(&item.path).await else {
            return;
        };
        if matches!(now.kind, EntryKind::Symlink { .. }) || now.size <= bytes {
            return;
        }
        let error = OpsError::SourceShort {
            path: item.path.clone(),
        };
        let failure = Failure::new(&self.src_path(&item.path), &error);
        self.job.update(|snapshot| snapshot.failures.push(failure));
    }

    /// Reads `dest` back; `verify_failed` when its checksum is not `expected`.
    pub(crate) async fn verify(
        &mut self,
        dest: &Path,
        expected: &blake3::Hash,
    ) -> Result<(), Step> {
        let reader = self.dst.open_read(dest).await?;
        let mut buffer = vec![0_u8; self.buffer_size];
        let mut hasher = blake3::Hasher::new();
        self.read_all(reader, dest, &mut buffer, |_, chunk| {
            hasher.update(chunk);
        })
        .await?;
        if hasher.finalize() == *expected {
            Ok(())
        } else {
            Err(OpsError::VerifyFailed {
                path: dest.to_path_buf(),
            }
            .into())
        }
    }

    /// Reads `reader` to its end, a buffer at a time, with a checkpoint before every read; each
    /// chunk goes to `sink`. A failure to read names `path`.
    pub(crate) async fn read_all<R: AsyncRead + Unpin>(
        &mut self,
        mut reader: R,
        path: &Path,
        buffer: &mut [u8],
        mut sink: impl FnMut(&mut Self, &[u8]),
    ) -> Result<(), Step> {
        loop {
            self.checkpoint().await?;
            let read = self.job.control.or_cancel(reader.read(buffer)).await?;
            let count = read.map_err(|error| OpsError::from_io(error, path))?;
            if count == 0 {
                return Ok(());
            }
            sink(self, &buffer[..count]);
        }
    }
}
