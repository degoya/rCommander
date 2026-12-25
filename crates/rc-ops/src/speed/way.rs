//! Which bytes of a job the speed limit counts (RC-130-83).
//!
//! Far is what lies on a server over SFTP or FTP, or in a plugin's tree that belongs to a
//! connection, such as object storage; an archive there is far too. Not far are this machine's
//! disks - a network drive and a WSL distribution among them, which the system reads and which the
//! queue cannot tell from a disk -, a device on a cable, and a plugin's tree without a connection.
//!
//! What a job reads from a far source counts, whichever part of it reads: the copy, the look at a
//! part file, a checksum, a packing, a virus check. What it writes to a far target counts when the
//! source is not far, so a copy from server to server counts once. Out of an archive onto a far
//! target the files written count instead of the archive read, since they can be many times its
//! size. What is read back from a far target counts always.

use std::sync::Arc;

use rc_vfs::{BackendId, Vfs};

use super::{SpeedLimit, vfs::LimitedFs};
use crate::{JobKind, control::Control, scan::base};

/// The two sides of one job, as the limit sees them.
pub(crate) struct Way {
    speed: Arc<SpeedLimit>,
    control: Control,
    /// The source's bytes count.
    source: bool,
    /// The target is far; `written` when what is written there counts, and not only what is read.
    target: bool,
    written: bool,
}

/// Whether `id` is reached over a connection of rCommander's own.
fn is_far(id: &BackendId) -> bool {
    match base(id) {
        BackendId::Plugin { connection_id, .. } => connection_id.is_some(),
        other => other.is_server(),
    }
}

/// The backend `kind` writes to; the one of its source, `source`, where it has no other.
fn target_of<'a>(kind: &'a JobKind, source: &'a BackendId) -> &'a BackendId {
    match kind {
        JobKind::Copy { target, .. }
        | JobKind::Move { target, .. }
        | JobKind::CopyAs { target, .. }
        | JobKind::MoveAs { target, .. }
        | JobKind::Extract { target, .. }
        | JobKind::Pack { target, .. }
        | JobKind::Split { target, .. }
        | JobKind::Combine { target, .. } => &target.backend,
        JobKind::ArchiveUpdate { archive, .. } => &archive.backend,
        _ => source,
    }
}

impl Way {
    /// The ways of a job `kind` whose source lies on `source`.
    pub(crate) fn of(
        kind: &JobKind,
        source: &BackendId,
        speed: Arc<SpeedLimit>,
        control: Control,
    ) -> Self {
        let from = is_far(source);
        let to = is_far(target_of(kind, source));
        let unpacks = to && matches!(kind, JobKind::Extract { .. });
        Self {
            speed,
            control,
            source: from && !unpacks,
            target: to,
            written: to && (!from || unpacks),
        }
    }

    /// The job's source `vfs`, its bytes counted where they are to be.
    pub(crate) fn source(&self, vfs: Arc<dyn Vfs>) -> Arc<dyn Vfs> {
        if self.source {
            self.limited(vfs, false)
        } else {
            vfs
        }
    }

    /// The job's target `vfs`, its bytes counted where they are to be.
    pub(crate) fn target(&self, vfs: Arc<dyn Vfs>) -> Arc<dyn Vfs> {
        if self.target {
            self.limited(vfs, self.written)
        } else {
            vfs
        }
    }

    /// The most bytes to hand the target's stream at once: under a limit a slice, so a buffer that
    /// takes long is counted, paused and cancelled piece by piece.
    pub(crate) fn piece(&self) -> usize {
        let slice = if self.written {
            self.speed.slice()
        } else {
            None
        };
        slice.unwrap_or(usize::MAX)
    }

    fn limited(&self, vfs: Arc<dyn Vfs>, written: bool) -> Arc<dyn Vfs> {
        Arc::new(LimitedFs::new(
            vfs,
            Arc::clone(&self.speed),
            self.control.clone(),
            written,
        ))
    }
}

#[cfg(test)]
#[path = "way_tests.rs"]
mod tests;
