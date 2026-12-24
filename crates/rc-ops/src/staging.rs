//! Where a copied file lands (RC-060-05): on a server it is written under a part name beside its
//! target and renamed once it is complete, so a cancel, a failure or a lost connection never
//! leaves a half file under the target's name - only `<name>.rcpart`. An overwritten file on a
//! server stays as it was until the new one is complete. A download from a server is written
//! the same way onto a local disk, and so is a copy from disk to disk (RC-080-04): a process
//! killed in the middle leaves its part, never a half file under the target's name, and the job
//! continues it after the restart. A file out of an archive, copied or unpacked, goes through a
//! part on a disk or a server too (RC-080-37): a damaged entry never costs the file it would
//! have replaced. Such a copy is staged but not resumable - it starts over and is not kept across
//! a restart. Into other backends (the tests' memory) a file is written in place and removed when
//! it does not complete.
//!
//! A lost connection keeps the part and the copy continues it (`resume.rs`, RC-060-07); a cancel
//! or another failure removes it, and a part that cannot be removed is logged - but never a
//! complete part whose old target is gone already ([`replace_by_rename`], RC-110-25): it is the
//! only copy on the server then, and stays. A part found where
//! a new copy's target is free is a conflict of its own - "resume" or "overwrite" - and a job put
//! back after a restart continues the part of the file it was writing without asking.
//!
//! What the file keeps of its source: the modification time, and the Unix mode where the source
//! has one and the target can hold one (never on Windows) - of a foreign source only what
//! [`kept_mode`] lets through; else only the read-only flag. The job's `keep_attributes` turns
//! all of it off.

use std::{path::Path, time::Duration};

use rc_vfs::{
    BackendId, Entry, EntryKind, SetAttributes, Settled, Vfs, VfsError, VfsPath, WriteMode,
    WriteStream,
};

use crate::{
    Failure, OpsError,
    resume::Placement,
    runner::{Runner, Step},
    temp_name::part_path,
    walk::Item,
};

/// Whether `backend` is a server: a transfer there goes through a part file and waits in the
/// lane of the connection.
pub(crate) fn is_remote(backend: &BackendId) -> bool {
    backend.is_server()
}

/// Whether a file written onto `dst` goes through a part file: onto a disk of this machine or a
/// server, from any source (RC-080-37).
pub(crate) fn is_staged(dst: &BackendId) -> bool {
    *dst == BackendId::Local || is_remote(dst)
}

/// Whether a copy from `src` to `dst` continues its part file and is kept across a restart: to
/// or from a server, and from disk to disk on this machine (RC-080-04). Out of an archive it
/// starts over.
pub(crate) fn is_resumable(src: &BackendId, dst: &BackendId) -> bool {
    // A part that root continues could be a link another user put there meanwhile (RC-120-78).
    !dst.is_root()
        && (is_remote(src)
            || is_remote(dst)
            || (*src == BackendId::Local && *dst == BackendId::Local))
}

/// [`is_staged`] with what a plugin's tree says for itself (RC-120-41): a part file where files are
/// renamed there, none where a file appears whole or not at all.
pub(crate) fn takes_parts(dst: &BackendId, vfs: &dyn Vfs) -> bool {
    match vfs.tree_features() {
        Some(tree) => tree.takes_parts(),
        None => is_staged(dst),
    }
}

/// [`is_resumable`] with a plugin's tree on either side (RC-120-41): onto one that continues its
/// files, and out of one - which reads from any offset - onto a disk or a server. Such a transfer
/// is continued while the program runs, and by the next copy that finds its part; it is not kept
/// across a restart, as the plugin may be gone by then.
pub(crate) fn continues_parts(src: &BackendId, dst: &BackendId, vfs: &dyn Vfs) -> bool {
    match vfs.tree_features() {
        Some(tree) => tree.continues_parts(),
        None => is_resumable(src, dst) || (src.is_plugin() && is_staged(dst) && !dst.is_root()),
    }
}

/// Whether what is read from `backend` comes out of a plugin's tree, an archive in one included.
fn reads_a_tree(backend: &BackendId) -> bool {
    match backend {
        BackendId::Archive { outer, .. } => reads_a_tree(&outer.backend),
        other => other.is_plugin(),
    }
}

/// Removes what a file that did not complete left at `path`: its part, or the file written in
/// place. Nothing there is fine; a refusal is logged with the path, as the file's outcome is
/// decided already.
pub(crate) async fn remove_leftover(vfs: &dyn Vfs, path: &Path) {
    match vfs.remove_file(path).await {
        Ok(()) | Err(VfsError::NotFound { .. }) => {}
        Err(error) => tracing::warn!(
            path = %path.display(),
            code = error.code(),
            "a file left by an incomplete copy could not be removed: {error}"
        ),
    }
}

/// Why [`replace_by_rename`] did not put a file at its target.
#[derive(Debug)]
pub struct Unreplaced {
    /// What the backend answered.
    pub error: VfsError,
    /// The old target was removed before the rename failed: what was to be renamed is the only
    /// copy left on the backend, and must stay.
    pub target_gone: bool,
}

/// Gives `from` the name `to`, replacing a file there - the one way a file is overwritten by a
/// rename (RC-110-25). In one step where the backend's rename replaces (the local one, SFTP's
/// `posix-rename`, [`Vfs::rename_replacing`]); a backend that answers `already_exists` (SFTP
/// version 3) has the old target removed first, and from then on a failure says so
/// ([`Unreplaced::target_gone`]): the caller keeps `from`. The engine writes a folder's
/// `descript.ion` on a server through it as well (RC-110-24).
pub async fn replace_by_rename(vfs: &dyn Vfs, from: &Path, to: &Path) -> Result<(), Unreplaced> {
    let kept = |error| Unreplaced {
        error,
        target_gone: false,
    };
    match vfs.rename_replacing(from, to).await {
        Err(VfsError::AlreadyExists { .. }) => replace_by_removing(vfs, from, to).await,
        renamed => renamed.map_err(kept),
    }
}

/// The second half of [`replace_by_rename`], for a backend whose rename does not replace: the
/// file `to` is removed, then `from` renamed. The caller knows that they are two files.
pub(crate) async fn replace_by_removing(
    vfs: &dyn Vfs,
    from: &Path,
    to: &Path,
) -> Result<(), Unreplaced> {
    vfs.remove_file(to).await.map_err(|error| Unreplaced {
        error,
        target_gone: false,
    })?;
    vfs.rename(from, to).await.map_err(|error| Unreplaced {
        error,
        target_gone: true,
    })
}

/// Why [`Runner::settle`] did not give a complete part its target's name.
pub(crate) struct Unsettled {
    pub(crate) step: Step,
    /// The part is the only copy left on the target's backend ([`Unreplaced::target_gone`]).
    pub(crate) keep_part: bool,
    /// The target is not the version agreed to any more: asked about again (`versions.rs`).
    pub(crate) taken: bool,
}

/// What a file's conflict check comes to: where it is written, skipped by an answer, or - a
/// restored job - found complete at its target already.
pub(crate) enum Resolved {
    Write(Placement),
    Skip,
    Complete,
}

/// Opens the part file `part` to be written from its start: created anew, never truncated - a
/// part left over is removed first, so a link a server put under its name is removed, not
/// written through (RC-080-12).
pub(crate) async fn open_part(
    vfs: &dyn Vfs,
    part: &Path,
    settled: Settled<'_>,
) -> Result<WriteStream, VfsError> {
    match vfs.open_settled(part, settled).await {
        Err(VfsError::AlreadyExists { .. }) => {
            vfs.remove_file(part).await?;
            vfs.open_settled(part, settled).await
        }
        opened => opened,
    }
}

/// The permission bits a file from another backend keeps at most: the owner's, group's and
/// others' read and execute, the owner's and group's write.
pub(crate) const FOREIGN_MODE_MASK: u32 = 0o775;

/// The mode a copy keeps of a source's `bits` on `src`: all of a file on this machine's disks;
/// of a server's, a device's or an archive's, no set-uid, set-gid or sticky bit, nothing
/// everyone may write, and nothing the process's umask takes away - a download would otherwise
/// be a set-uid program of the person's, or a file another account may change, though `chmod`
/// itself applies no umask (`sftp get -p` and `tar` mask too, RC-080-70).
pub(crate) fn kept_mode(bits: u32, src: &BackendId) -> u32 {
    if *src == BackendId::Local {
        bits
    } else {
        foreign_mode(bits)
    }
}

/// What a file from another backend keeps of the mode `bits` ([`kept_mode`]); unpacking holds an
/// archive's entries to it as well.
pub(crate) fn foreign_mode(bits: u32) -> u32 {
    foreign_mode_under(bits, rc_vfs::umask())
}

/// [`foreign_mode`] under the umask `umask`.
pub(crate) fn foreign_mode_under(bits: u32, umask: u32) -> u32 {
    bits & FOREIGN_MODE_MASK & !umask
}

/// How far apart two modification times may be and still count as one: a server keeps whole
/// seconds, FAT two.
const SAME_TIME: Duration = Duration::from_secs(2);

impl Runner {
    /// The part file an interrupted copy left where the free target `dest` would be: a file, on a
    /// transfer that resumes; `None` otherwise.
    pub(crate) async fn leftover_part(&self, dest: &Path) -> Result<Option<Entry>, Step> {
        if !self.resumable {
            return Ok(None);
        }
        match self.dst.stat(&part_path(dest)).await {
            Ok(part) if !part.is_dir_like() => Ok(Some(part)),
            Ok(_) | Err(VfsError::NotFound { .. }) => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    /// A restored job meeting the part of a file it was writing before the restart: continued
    /// while the source is unchanged ([`crate::FileMark`]), else started over - in both cases
    /// without asking, as the job had decided. An unmarked part (a small file) has no mark to
    /// hold the source to, so it starts over. `None` for every other file, and for one that would
    /// replace a target of a synchronization: what was seen of that is not known any more
    /// (`seen.rs`), so it is met like any other.
    pub(crate) async fn restored_placement(
        &self,
        item: &Item,
        dest: &Path,
    ) -> Result<Option<Placement>, Step> {
        if !self.restored || self.leftover_part(dest).await?.is_none() {
            return Ok(None);
        }
        let mark = self
            .mark
            .as_ref()
            .filter(|mark| mark.is_of(&item.path, dest));
        if mark.is_none() {
            // An unmarked file (a small one), where its target is still free: started over, as
            // nothing tells whether its source changed since the part was written.
            return match self.dst.stat(dest).await {
                Err(VfsError::NotFound { .. }) => Ok(Some(Placement::new(
                    dest.to_path_buf(),
                    WriteMode::CreateNew,
                ))),
                Ok(_) => Ok(None),
                Err(error) => Err(error.into()),
            };
        }
        let mut replace = mark.is_some_and(|mark| mark.replace);
        if replace && self.options.as_seen {
            match self.dst.stat(dest).await {
                // Gone since: nothing is replaced, so the part goes on.
                Err(VfsError::NotFound { .. }) => replace = false,
                Ok(_) => return Ok(None),
                Err(error) => return Err(error.into()),
            }
        }
        Ok(Some(Placement {
            dest: dest.to_path_buf(),
            mode: if replace {
                WriteMode::Truncate
            } else {
                WriteMode::CreateNew
            },
            resume: mark.is_some_and(|mark| mark.unchanged(&item.entry)),
        }))
    }

    /// Whether a restored job finds `item` already copied: a file of the source's size, and of
    /// its modification time where the job keeps times. Counted as done, never asked about. A
    /// move removes the source of such a file, so there it takes both times known and the same:
    /// a foreign file of the same size is met as a conflict.
    pub(crate) fn already_complete(&self, item: &Item, existing: &Entry) -> bool {
        if existing.is_dir_like() || existing.size != item.entry.size {
            return false;
        }
        if !self.options.keep_attributes {
            return !self.moving;
        }
        match (existing.modified, item.entry.modified) {
            (Some(a), Some(b)) => {
                let apart = a.duration_since(b).or_else(|_| b.duration_since(a));
                apart.is_ok_and(|apart| apart < SAME_TIME)
            }
            _ => !self.moving,
        }
    }

    /// Gives the complete part file its target's name. SFTP's rename does not replace an entry
    /// (version 3), so an overwrite goes through [`replace_by_rename`] and a file that took the
    /// free name meanwhile fails the copy with `already_exists`. The local rename and an FTP
    /// server's `RNTO` replace what they find, so onto a free name there it is the rename that
    /// refuses (`rename_no_replace`: the local one in one call, RC-080-56; on FTP after a look,
    /// RC-120-13). A refusal names the target as the side that failed, and says whether the part
    /// must stay.
    pub(crate) async fn settle(
        &mut self,
        part: &Path,
        dest: &Path,
        mode: WriteMode,
    ) -> Result<(), Box<Unsettled>> {
        if let Some(version) = self.replaced(dest, mode).cloned() {
            return self.settle_onto(part, dest, &version).await;
        }
        let sftp = matches!(self.dst_id, Some(BackendId::Sftp { .. }));
        let renamed = match mode {
            WriteMode::CreateNew if !sftp => self.dst.rename_no_replace(part, dest).await,
            WriteMode::Truncate => match replace_by_rename(self.dst.as_ref(), part, dest).await {
                Ok(()) => Ok(()),
                Err(unreplaced) if unreplaced.target_gone => {
                    tracing::warn!(
                        part = %part.display(),
                        code = unreplaced.error.code(),
                        "the overwritten file is gone and its replacement could not be renamed; \
                         the complete part file stays"
                    );
                    return Err(Box::new(Unsettled {
                        step: self.target_refused(unreplaced.error, dest),
                        keep_part: true,
                        taken: false,
                    }));
                }
                Err(unreplaced) => Err(unreplaced.error),
            },
            _ => self.dst.rename(part, dest).await,
        };
        renamed.map_err(|error| {
            // Boxed: a step carries a path, whose backend grew with a plugin's format (RC-120-40).
            Box::new(Unsettled {
                step: self.target_refused(error, dest),
                keep_part: false,
                taken: false,
            })
        })
    }

    /// What the part of `item` for `dest` is given as it is closed, on a target that does it so
    /// ([`Vfs::settles_new_files`]): the owner and rights of the file it replaces, else the
    /// source's rights as [`Runner::preserve`] keeps them, and its time.
    pub(crate) fn settled<'a>(
        &self,
        item: &Item,
        dest: &'a Path,
        mode: WriteMode,
        size: Option<u64>,
    ) -> Settled<'a> {
        let keep = self.options.keep_attributes;
        Settled {
            replaces: (mode == WriteMode::Truncate).then_some(dest),
            mode: self.settled_mode(item),
            modified: item.entry.modified.filter(|_| keep),
            size,
        }
    }

    /// Whether the part of a copy that ended early - cancelled or failed - stays: on a plugin's
    /// tree that continues it (RC-120-41), as the next copy there offers. One that failed its check
    /// is no start of the source, nor is one of a source that changed (RC-130-13).
    pub(crate) fn part_stays(&self, step: &Step) -> bool {
        let useless = match step {
            Step::Fail(OpsError::VerifyFailed { .. }) => true,
            Step::Fail(OpsError::Vfs(error)) => error.is_file_changed(),
            _ => false,
        };
        self.resumable && self.dst.tree_features().is_some() && !useless
    }

    /// Whether what is under the name of a file written in place is the old file, or none, until
    /// the new one is whole: on a portable device (RC-110-25) and on a plugin's tree whose writes
    /// are whole (RC-120-41). A stream let go leaves nothing there.
    pub(crate) fn writes_whole(&self) -> bool {
        matches!(self.dst_id, Some(BackendId::Device { .. }))
            || self
                .dst
                .tree_features()
                .is_some_and(|tree| tree.whole_writes)
    }

    /// The size a portable device (RC-110-16) or a plugin's tree (RC-120-41) wants before a file's
    /// first byte, so it streams the file instead of keeping it whole first: the source file's as
    /// it is now, not as the walk listed it, so a file that changed since - and its retry - still
    /// copies. `None` onto any other target, for a link, or when the source cannot say; the target
    /// then keeps it. `None` too from one plugin's tree into another or itself: a write holds one
    /// of the few stores of its tree until the last byte came, and would wait for ever for bytes
    /// that a store which is not there has to read.
    pub(crate) async fn size_first(&self, item: &Item) -> Option<u64> {
        let wanted = matches!(self.dst_id, Some(BackendId::Device { .. }))
            || (self.dst.tree_features().is_some() && !reads_a_tree(&self.src_id));
        if !wanted || !matches!(item.entry.kind, EntryKind::File) {
            return None;
        }
        let now = self.src.stat(&item.path).await.ok()?;
        matches!(now.kind, EntryKind::File).then_some(now.size)
    }

    /// The rights the copy of `item` keeps of its source; `None` where the job keeps none or the
    /// source has none.
    pub(crate) fn settled_mode(&self, item: &Item) -> Option<u32> {
        let bits = item.entry.attributes.mode;
        bits.filter(|_| self.options.keep_attributes)
            .map(|bits| kept_mode(bits, &self.src_id))
    }

    /// Carries the modification time and the attributes of `item` over to `dest`, where the
    /// target can hold them and the job keeps them - in one call, which a server answers in one
    /// request (RC-120-27). A refusal costs nothing but the attribute: the job lists the first
    /// ([`Runner::attributes_not_kept`]).
    pub(crate) async fn preserve(&mut self, item: &Item, dest: &Path) {
        // A part that is settled had them on its handle already ([`Runner::settled`]).
        if !self.options.keep_attributes || self.dst.settles_new_files() {
            return;
        }
        let entry = &item.entry;
        let capabilities = self.dst.capabilities();
        let modified = entry.modified.filter(|_| capabilities.set_mtime);
        let mode = entry
            .attributes
            .mode
            .filter(|_| capabilities.unix_mode)
            .map(|bits| kept_mode(bits, &self.src_id));
        let readonly = (mode.is_none() && entry.attributes.readonly).then_some(true);
        let change = SetAttributes { mode, readonly };
        if modified.is_none() && change == SetAttributes::default() {
            return;
        }
        let kept = self.dst.set_mtime_and_attributes(dest, modified, change);
        if let Err(error) = kept.await {
            self.attributes_not_kept(&item.path, dest, &error);
        }
    }

    /// The target refused the time or the rights of `dest`, the copy of `source` (RC-120-26):
    /// the first of the job is listed once (`attributes_not_kept`) and logged, the later ones
    /// only logged at debug level, as a zone not kept is (`zone_keep.rs`). The copy stands. A
    /// target that cannot hold the attribute at all (`unsupported`: the read-only flag over FTP,
    /// a portable device) refused nothing, as where its capabilities say so.
    pub(crate) fn attributes_not_kept(&mut self, source: &Path, dest: &Path, error: &VfsError) {
        if matches!(error, VfsError::Unsupported { .. }) {
            return;
        }
        if self.attributes_listed {
            tracing::debug!(
                code = error.code(),
                "another copy without its time or rights"
            );
            return;
        }
        self.attributes_listed = true;
        tracing::warn!(
            code = error.code(),
            "the target did not keep a copy's time or rights; the job lists the first"
        );
        let mut failure = Failure::new(
            &self.src_path(source),
            &OpsError::AttributesNotKept {
                path: dest.to_path_buf(),
            },
        );
        failure.target = self.dst_id.clone().map(|backend| {
            Box::new(VfsPath {
                backend,
                path: dest.to_path_buf(),
            })
        });
        self.job.update(|snapshot| snapshot.failures.push(failure));
    }
}

#[cfg(test)]
#[path = "staging_tests.rs"]
mod tests;
