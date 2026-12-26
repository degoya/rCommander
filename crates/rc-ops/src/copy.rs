//! Copy and move: every entry streamed from the source backend into the target backend.
//!
//! A file is `open_read` → a few buffers → `open_write`, both streams at once
//! (`stream_pair.rs`), with a pause and cancel check before each buffer; nothing in here knows
//! where either backend keeps its files. A file whose copy
//! does not complete - cancelled, failed, or not verifying - is removed from the target. On a
//! server and on this machine's disks the file is written under a part name and renamed when
//! complete (`staging.rs`), also out of an archive (RC-080-37); into other backends it is
//! written in place - onto a portable device with its size stated first, so the device streams
//! it and the progress is its upload's (RC-110-16). From disk to disk a larger file goes through
//! the operating system's own copy instead, with the same progress, pause and cancel
//! (`system_copy.rs`, RC-110-65).
//!
//! A copy to or from a server goes through `<name>.rcpart` on the target, also onto a local disk -
//! a download that broke off must leave its part to be continued - and survives a lost
//! connection (`resume.rs`, RC-060-07). A copy from disk to disk goes the same way (RC-080-04,
//! unlike Total Commander, which writes in place): a process killed in the middle must not leave
//! a half file under the target's name, and an overwritten file stays whole until its new
//! contents are.
//!
//! Moving within one backend renames (a whole directory at once where its target is free) and
//! falls back to copying when the backend reports another device. Otherwise each copied file's
//! size is checked on the target - and against the source where the stream ended early - and only
//! then is its source removed, and each source directory once it is empty. A restored move
//! removes the source of a file it finds complete at its target. A target that is the source
//! itself, over another path or backend, fails the file instead (`same_place.rs`). Modification
//! times and attributes are kept where the target can hold them (`staging.rs`).
//!
//! A link to a folder goes by `ops.copy_links` (`links.rs`, RC-080-63): renamed by a move
//! within one backend, else copied as the folder's contents, made anew as a link, or skipped;
//! the directories, links walked into among them, are `copy_dirs.rs`'.

use std::{
    io,
    path::{Path, PathBuf},
    sync::Arc,
};

use rc_vfs::{BackendId, Entry, EntryKind, TargetKind, Vfs, VfsError, VfsPath, WriteMode};

use crate::{
    CopyLinks, Failure, OpsError,
    copy_dirs::{DirDone, DirOutcome, OpenLink, subtree_end},
    links::{LinkDone, is_dir_link},
    name::{check_target, keeps_windows_rules},
    resume::Placement,
    runner::{Runner, Step, Stop, attempt},
    staging::{Resolved, continues_parts, open_part, remove_leftover, takes_parts},
    stream_pair::Streams,
    temp_name::part_path,
    walk::{Item, Subtrees},
    write_guard::Written,
};

/// How a file reached its target.
#[derive(PartialEq, Eq)]
pub(crate) enum Moved {
    Copied,
    Renamed,
    /// The free name was taken since the conflict check; nothing moved (RC-080-56).
    Taken,
}

/// Whether a failed rename means "not this way" rather than "not at all".
pub(crate) fn falls_back(error: &VfsError) -> bool {
    match error {
        VfsError::Io { source, .. } => source.kind() == io::ErrorKind::CrossesDevices,
        VfsError::Unsupported { .. } => true,
        _ => false,
    }
}

/// Whether a stream can copy the entry: a file, or a link to one (its contents are copied).
fn copyable(entry: &Entry) -> bool {
    matches!(
        entry.kind,
        EntryKind::File
            | EntryKind::Symlink {
                target_kind: Some(TargetKind::File),
                ..
            }
    )
}

impl Runner {
    /// Whether `item` is a link its listing did not tell the target of (FTP lists links that way
    /// by default, RC-080-46) that leads to a file: then its contents are copied, as a resolved
    /// one's are.
    async fn link_to_a_file(&self, item: &Item) -> bool {
        let unresolved = matches!(
            item.entry.kind,
            EntryKind::Symlink {
                target_kind: None,
                ..
            }
        );
        unresolved
            && self
                .src
                .stat(&item.path)
                .await
                .is_ok_and(|entry| copyable(&entry))
    }
}

/// Gives the one source of `items` the name `name`: its own path below the target, and the
/// first part of every path below it.
fn rename_top(items: &mut [Item], name: &Path) {
    for item in items {
        let mut parts = item.rel.components();
        parts.next();
        let rest = parts.as_path();
        // `join("")` would add a trailing separator.
        item.rel = if rest.as_os_str().is_empty() {
            name.to_path_buf()
        } else {
            name.join(rest)
        };
    }
}

/// Makes sure the directory `path` exists, with its parents.
pub(crate) async fn ensure_dir(vfs: &dyn Vfs, path: &Path) -> Result<(), Step> {
    match vfs.stat(path).await {
        Ok(entry) if entry.is_dir_like() => Ok(()),
        Ok(_) => Err(VfsError::NotADirectory {
            path: path.to_path_buf(),
        }
        .into()),
        Err(VfsError::NotFound { .. }) => Ok(vfs.mkdir(path, true).await?),
        Err(error) => Err(error.into()),
    }
}

impl Runner {
    /// Copies (or moves) every source into the directory `target`.
    pub(crate) async fn transfer(
        &mut self,
        sources: &[VfsPath],
        target: &VfsPath,
        moving: bool,
    ) -> Result<(), Stop> {
        self.transfer_named(sources, target, moving, None).await
    }

    /// Copies (or moves) the one entry `source` to `target`, the path it gets: a copy under
    /// another name, a rename.
    pub(crate) async fn transfer_as(
        &mut self,
        source: &VfsPath,
        target: &VfsPath,
        moving: bool,
    ) -> Result<(), Stop> {
        // The queue refused a target without a parent or a name.
        let (Some(dir), Some(name)) = (target.path.parent(), target.path.file_name()) else {
            return Ok(());
        };
        let dir = VfsPath {
            backend: target.backend.clone(),
            path: dir.to_path_buf(),
        };
        let name = PathBuf::from(name);
        self.transfer_named(std::slice::from_ref(source), &dir, moving, Some(&name))
            .await
    }

    /// Copies (or moves) every source into the directory `target`; with `name`, the one source
    /// arrives under that name.
    async fn transfer_named(
        &mut self,
        sources: &[VfsPath],
        target: &VfsPath,
        moving: bool,
        name: Option<&Path>,
    ) -> Result<(), Stop> {
        self.rename_ok =
            moving && self.src_id == target.backend && self.src.capabilities().rename_across_dirs;
        self.moving = moving;
        self.staged = takes_parts(&target.backend, self.dst.as_ref());
        self.resumable = continues_parts(&self.src_id, &target.backend, self.dst.as_ref());
        self.dst_id = Some(target.backend.clone());
        self.zone.onto(&target.backend);
        let dst = Arc::clone(&self.dst);
        if attempt!(self, target, ensure_dir(dst.as_ref(), &target.path).await).is_none() {
            return Ok(());
        }
        let follow = self.options.copy_links == CopyLinks::Contents;
        let (mut items, marks) = self.plan_following(sources, follow).await?;
        if let Some(name) = name {
            rename_top(&mut items, name);
        }
        let on_target = |path: &Path| VfsPath {
            backend: target.backend.clone(),
            path: path.to_path_buf(),
        };
        // Subtrees done in one step (renamed) or given up (skipped): their items are counted.
        let mut subtrees = Subtrees::new(&items);
        // Directories made or merged, in plan order; the links walked into still being copied.
        let mut dirs: Vec<DirDone> = Vec::new();
        let mut open: Vec<OpenLink> = Vec::new();
        // Names out of an archive are judged as unpacking judges them, everywhere (RC-080-12).
        let strict = keeps_windows_rules(&target.backend)
            || matches!(self.src_id, BackendId::Archive { .. });
        for (at, item) in items.iter().enumerate() {
            self.close_links(&mut open, &mut dirs, at);
            if subtrees.skipped(at) {
                continue;
            }
            self.checkpoint().await?;
            let mark = marks.get(at).copied().unwrap_or_default();
            let to = target.path.join(&item.rel);
            // On a local Windows folder every name keeps Windows' rules, the sources' own too: a
            // listed `a:b` is no stream there, `con` no device (RC-080-12).
            let named = || check_target(&item.rel, strict).map_err(Step::from);
            if attempt!(self, &on_target(&to), named()).is_none() {
                let (files, bytes) = subtrees.give_up(at);
                self.count_done(files, bytes);
                continue;
            }
            if item.entry.kind == EntryKind::Dir {
                let outcome = attempt!(
                    self,
                    &on_target(&to),
                    self.transfer_dir(item, &to, mark).await
                );
                let made = match outcome {
                    Some(DirOutcome::Created) => true,
                    Some(DirOutcome::Merged) => false,
                    Some(DirOutcome::Renamed) | None => {
                        let (files, bytes) = subtrees.give_up(at);
                        self.count_done(files, bytes);
                        continue;
                    }
                };
                if mark.link {
                    open.push(OpenLink {
                        end: subtree_end(&items, at),
                        dir: dirs.len(),
                        counts: self.counts(),
                    });
                }
                dirs.push(DirDone {
                    from: item.path.clone(),
                    to,
                    made,
                    entry: item.entry.clone(),
                    mark,
                    whole: false,
                });
            } else if is_dir_link(&item.entry) {
                let source = self.src_path(&item.path);
                let moving = moving && !mark.below;
                match attempt!(self, &source, self.dir_link(item, &to, moving).await) {
                    Some(LinkDone::Skipped) => self.count_skipped(item.entry.size),
                    Some(LinkDone::Made) if moving => {
                        self.remove_source(item, &source).await?;
                        self.count_done(1, item.entry.size);
                    }
                    _ => self.count_done(1, item.entry.size),
                }
            } else if copyable(&item.entry) || self.link_to_a_file(item).await {
                // Below a link walked into a file is copied, never renamed away or removed.
                let renaming = self.rename_ok;
                if mark.below {
                    self.rename_ok = false;
                }
                let copied = self
                    .transfer_file(item, &on_target(&to), moving && !mark.below)
                    .await;
                if mark.below {
                    self.rename_ok = renaming;
                }
                copied?;
            } else {
                let failure = Failure::new(
                    &self.src_path(&item.path),
                    &OpsError::NotCopyable {
                        path: item.path.clone(),
                    },
                );
                self.job.update(|snapshot| snapshot.failures.push(failure));
                self.count_done(1, item.entry.size);
            }
        }
        self.close_links(&mut open, &mut dirs, items.len());
        self.finish_dirs(&dirs, moving).await;
        Ok(())
    }

    /// One file: the conflict, the copy, and when moving the source's removal.
    async fn transfer_file(
        &mut self,
        item: &Item,
        target: &VfsPath,
        moving: bool,
    ) -> Result<(), Stop> {
        let source = self.src_path(&item.path);
        let size = item.entry.size;
        let mut asked_again = false;
        let (moved, landed) = loop {
            let resolved = attempt!(self, target, self.resolve(item, &source, target).await);
            let placement = match resolved {
                Some(Resolved::Write(placement)) => placement,
                Some(Resolved::Skip) => {
                    self.count_skipped(size);
                    return Ok(());
                }
                // A restored job's file is there already: a move still owes its source's removal.
                Some(Resolved::Complete) if moving => {
                    let there = Placement::new(target.path.clone(), WriteMode::Truncate);
                    if self.may_remove(item, &source, &there).await? {
                        self.remove_source(item, &source).await?;
                    }
                    self.count_done(1, size);
                    return Ok(());
                }
                Some(Resolved::Complete) => {
                    self.count_skipped(size);
                    return Ok(());
                }
                None => {
                    self.count_done(1, size);
                    return Ok(());
                }
            };
            self.progress.begin_file(source.clone(), size);
            let start = self.progress.bytes_done;
            let moved = attempt!(self, &source, {
                self.progress.restart_file(start);
                // Judged again right before it is opened, a restored job's file too (RC-080-42).
                match self.admit(&item.path).await {
                    Err(refused) => Err(refused.into()),
                    Ok(()) => self.copy_placed(item, &placement, moving).await,
                }
            });
            self.progress.bytes_done = start;
            match moved {
                // A file took the free name since the conflict check: asked about again, once.
                Some(Moved::Taken) if !asked_again => asked_again = true,
                Some(Moved::Taken) => {
                    let taken = OpsError::Vfs(VfsError::AlreadyExists {
                        path: placement.dest.clone(),
                    });
                    let failure = Failure::new(&source, &taken);
                    self.job.update(|snapshot| snapshot.failures.push(failure));
                    break (None, None);
                }
                moved => break (moved, Some(placement)),
            }
        };
        if moved == Some(Moved::Renamed) {
            // Renamed in place: nothing streamed, and the file is whole at its target.
            self.progress.file_bytes_done = size;
        }
        if moving
            && moved == Some(Moved::Copied)
            && let Some(placement) = landed
            && self.may_remove(item, &source, &placement).await?
        {
            self.remove_source(item, &source).await?;
        }
        self.count_done(1, size);
        Ok(())
    }

    /// Makes a moved file's copy at `dest` durable before its source goes: on the target's disk,
    /// not only in the page cache, which a crash or a pulled drive would lose with the source
    /// already removed. Whether it is (a failure the person skipped keeps the source).
    pub(crate) async fn sync_target(&mut self, dest: &Path) -> Result<bool, Stop> {
        let dst = Arc::clone(&self.dst);
        let shown = VfsPath {
            backend: self.dst_id.clone().unwrap_or(BackendId::Local),
            path: dest.to_path_buf(),
        };
        let synced = attempt!(self, &shown, dst.sync(dest).await.map_err(Step::from));
        Ok(synced.is_some())
    }

    /// Renames (moving within one backend) or streams the file to `dest`; whatever is left of
    /// a copy that did not complete is removed - but not the old file of an overwrite where writes
    /// are whole ([`Runner::writes_whole`]), and not a complete part whose old target is gone
    /// ([`Runner::settle`]). A new file is made as one all the way down: the name taken since the
    /// conflict check is [`Moved::Taken`] there, and the file under it is nobody's leftover; so is
    /// a file to be replaced that is another version by now (`versions.rs`, RC-130-13).
    pub(crate) async fn copy_one(
        &mut self,
        item: &Item,
        dest: &Path,
        mode: WriteMode,
    ) -> Result<Moved, Step> {
        self.admit_write(dest, Written::File).await?;
        if self.rename_ok {
            // Renamed, a link stays one; copied, it is the file it leads to.
            if matches!(item.entry.kind, EntryKind::Symlink { .. }) {
                self.admit_link(&item.path, dest).await?;
            }
            let renamed = match mode {
                WriteMode::CreateNew => self.src.rename_no_replace(&item.path, dest).await,
                WriteMode::Truncate => self.rename_over(item, dest).await?,
                WriteMode::Append => self.src.rename(&item.path, dest).await,
            };
            if let Err(error) = &renamed
                && self.taken(dest, mode, error).await
            {
                return Ok(Moved::Taken);
            }
            match renamed {
                Ok(()) => return Ok(Moved::Renamed),
                Err(error) if falls_back(&error) => self.rename_ok = false,
                Err(error) => return Err(error.into()),
            }
            if mode == WriteMode::Truncate {
                self.apart(item, dest).await?;
            }
            // A move to another disk: the system's copy where it can, on a server the server's
            // (RC-110-65, RC-130-87).
            let placement = Placement::new(dest.to_path_buf(), mode);
            if let Some(moved) = self.copy_by_system(item, &placement).await? {
                return Ok(moved);
            }
        }
        self.failed_on = None;
        self.target_answered = false;
        // Staged, the copy is written under a part name, replaced when it is left over.
        let part = self.staged.then(|| part_path(dest));
        let written = part.as_deref().unwrap_or(dest);
        let pair = self.one_ftp_pair().await?;
        let size = self.size_first(item).await;
        self.same_source(item).await?;
        let reader = self.open_source(&item.path, 0).await?;
        let opened = match (&part, size) {
            (Some(part), _) => {
                open_part(
                    self.dst.as_ref(),
                    part,
                    self.settled(item, dest, mode, size),
                )
                .await
            }
            (None, size) => self.open_target(written, mode, size).await,
        };
        let in_place = part.is_none() && self.dst.tree_features().is_some();
        let writer = match opened {
            Ok(writer) => writer,
            Err(error) => {
                if in_place && self.taken(dest, mode, &error).await {
                    return Ok(Moved::Taken);
                }
                return Err(self.target_refused(error, written));
            }
        };
        let streams = Streams {
            reader,
            writer,
            kept_first: self.kept_first(size),
        };
        let hasher = blake3::Hasher::new();
        let landed = self.land(item, streams, pair, written, hasher, 0).await;
        // The target's own answer: a source that changed is the file's failure.
        if let Err(Step::Fail(OpsError::Vfs(error))) = &landed
            && in_place
            && self.target_answered
            && self.taken(dest, mode, error).await
        {
            self.failed_on = None;
            return Ok(Moved::Taken);
        }
        let mut keep = false;
        let landed = match (landed, &part) {
            (Ok(()), Some(part)) => match self.settle(part, dest, mode).await {
                Ok(()) => Ok(()),
                Err(unsettled) if unsettled.taken => return Ok(Moved::Taken),
                Err(unsettled) => {
                    keep = unsettled.keep_part;
                    Err(unsettled.step)
                }
            },
            (other, _) => other,
        };
        if let Err(step) = landed {
            match &part {
                Some(part) if !keep => remove_leftover(self.dst.as_ref(), part).await,
                Some(_) => {}
                // The old file (RC-110-25), or another's, may be there.
                None => self.clear_target(dest, mode, &step).await,
            }
            return Err(step);
        }
        self.has_arrived(dest);
        self.keep_zone(item, dest).await;
        self.preserve(item, dest).await;
        Ok(Moved::Copied)
    }
}
