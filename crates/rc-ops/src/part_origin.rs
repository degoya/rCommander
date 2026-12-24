//! Whose part file a copy meets (RC-130-25), and what that asks of it before it is continued.
//!
//! A part this run began holds what this run read of the source, so its tail is enough
//! (`resume.rs`). One that was there before - an earlier copy's, or this job's from before a
//! restart - may come from the source as it was then, and files such as disk images are alike over
//! long stretches: a move, which removes the source afterwards, compares all of it first and starts
//! the file over where it differs. A copy goes by the tail, as its source stays. A part nobody
//! agreed to continue is replaced, also after a lost connection.

use std::path::Path;

use tokio::io::AsyncReadExt;

use crate::{
    resume::{Placement, is_connection_lost},
    runner::{Runner, Step},
    walk::Item,
};

/// Where the part file of the file being copied comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PartOrigin {
    /// Not looked at, or not to be continued: the file starts over.
    Unknown,
    /// There before this run, and to be continued by an answer or a restored job.
    Earlier,
    /// Begun by this run, or compared whole by it.
    ThisRun,
}

impl PartOrigin {
    pub(crate) fn of(placement: &Placement) -> Self {
        if placement.resume {
            Self::Earlier
        } else {
            Self::Unknown
        }
    }
}

impl Runner {
    /// Whether the first `len` bytes of `part`, its tail already compared, may be continued. Read
    /// whole only for a move onto an earlier part; a job that verifies checks the whole file after
    /// the copy, before its source goes.
    pub(crate) async fn trusted(
        &mut self,
        item: &Item,
        part: &Path,
        len: u64,
        origin: &mut PartOrigin,
    ) -> Result<bool, Step> {
        if *origin != PartOrigin::Earlier || !self.moving || self.options.verify {
            return Ok(true);
        }
        let alike = match self.starts_with_part(&item.path, part, len).await {
            // One that cannot be compared is not continued.
            Err(Step::Fail(error)) if !is_connection_lost(&error) => false,
            compared => compared?,
        };
        if alike {
            *origin = PartOrigin::ThisRun;
        }
        Ok(alike)
    }

    /// Whether the first `len` bytes of `source` and `part` are the same. One is read after the
    /// other: two streams of one FTP server at once would need its turn ([`Runner::one_ftp_pair`]).
    async fn starts_with_part(
        &mut self,
        source: &Path,
        part: &Path,
        len: u64,
    ) -> Result<bool, Step> {
        let mut theirs = blake3::Hasher::new();
        self.hash_prefix(source, len, &mut theirs).await?;
        let mut ours = blake3::Hasher::new();
        let reader = self.dst.open_read(part).await?.take(len);
        let mut buffer = vec![0_u8; self.buffer_size];
        self.read_all(reader, part, &mut buffer, |_, chunk| {
            ours.update(chunk);
        })
        .await?;
        Ok(ours.count() == len && theirs.finalize() == ours.finalize())
    }

    /// Feeds the source's first `len` bytes to `hasher`, for the check after a continued copy.
    pub(crate) async fn hash_prefix(
        &mut self,
        source: &Path,
        len: u64,
        hasher: &mut blake3::Hasher,
    ) -> Result<(), Step> {
        let reader = self.open_source(source, 0).await?.take(len);
        let mut buffer = vec![0_u8; self.buffer_size];
        self.read_all(reader, source, &mut buffer, |_, chunk| {
            hasher.update(chunk);
        })
        .await
    }
}
