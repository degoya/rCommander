//! The job side of an archive update: the sources planned, the archive looked at (read-only,
//! format, room), its entries scanned, the names that exist asked about, the rewrite run as one
//! blocking task with its progress, and the new archive put in place of the old one.

use std::{
    collections::{BTreeSet, HashMap, HashSet},
    io,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use rc_vfs::{
    ArchiveFormat, ArchiveStamp, Entry, EntryKind, VfsError, VfsPath, detect_format_with, long_path,
};
use tokio::sync::watch;

use super::{Change, Kind, Old, Rewrite, Stats, needed_space, ops_error, prefix, rewrite, scan};
use crate::recover::LogPanic as _;
use crate::{
    Failure, JobState, OpsError, PackFormat, PackSettings,
    conflict::Decision,
    pack::{
        Group,
        follow::remove_temp,
        write::{Feed, Member, MemberKind, panicked},
    },
    runner::{Runner, Step, Stop, attempt},
    walk::Item,
};

/// How often the new archive is tried onto the old one while the old one is still open: a reading
/// session that was let go closes its file a moment later.
const REPLACE_TRIES: u32 = 5;
const REPLACE_PAUSE: Duration = Duration::from_millis(100);

/// The new entries that go in, and the folders that are already there (their contents merge).
pub(super) type Settled = (Vec<(Member, Item)>, Vec<Item>);

impl Runner {
    /// Adds `change.add` under `change.under` to the archive and drops the entries
    /// `change.remove`; with `delete_sources` the added files go once the archive is replaced.
    pub(crate) async fn archive_update(&mut self, change: &Change<'_>) -> Result<(), Stop> {
        let items = if change.add.is_empty() {
            self.job
                .update(|snapshot| snapshot.state = JobState::Running);
            self.tick(true);
            Vec::new()
        } else if change.settings.recurse {
            self.plan(change.add).await?
        } else {
            self.plan_flat(change.add).await?
        };
        // An MCP job adds no file its read guard refuses now (RC-080-42).
        let items = self.admitted(items).await?;
        let files: Vec<&Item> = items.iter().filter(|item| item.is_file()).collect();
        let (count, bytes) = (
            files.len() as u64,
            files.iter().map(|item| item.entry.size).sum::<u64>(),
        );
        let start = self.progress.bytes_done;
        let archive = change.archive;
        let added = attempt!(self, archive, {
            self.progress.restart_file(start);
            match self.update_once(change, &items).await {
                // The entries to remove were chosen in an archive that is no more: no further
                // try can find it again, so none is offered (RC-130-19).
                Err(Step::Fail(error @ OpsError::ArchiveChanged { .. }))
                    if !change.remove.is_empty() =>
                {
                    let failure = Failure::new(archive, &error);
                    Err(Step::Stop(Stop::Failed(Box::new(failure))))
                }
                done => done,
            }
        });
        self.progress.bytes_done = start;
        self.count_done(count, bytes);
        if let Some(added) = added
            && change.settings.delete_sources
        {
            self.delete_packed(&added).await?;
        }
        Ok(())
    }

    /// One try at the update; the items added (and the folders merged), for a move.
    async fn update_once(
        &mut self,
        change: &Change<'_>,
        items: &[Item],
    ) -> Result<Vec<Item>, Step> {
        let archive = change.archive;
        let path = &archive.path;
        // An MCP job changes no archive where MCP never writes (`write_guard.rs`).
        self.admit_write_on(&archive.backend, path).await?;
        let stamp = self.stamp(archive).await?;
        // Before anything is read: `take_place` compares with this state again, so what is
        // scanned in between is the archive the entries were chosen in, or nothing is written.
        if !change.remove.is_empty() && change.stamp != Some(stamp) {
            return Err(OpsError::ArchiveChanged { path: path.clone() }.into());
        }
        let format = detect_format_with(&self.dst, path, &self.archive)
            .await?
            .ok_or_else(|| OpsError::NotAnArchive { path: path.clone() })?;
        if let ArchiveFormat::Plugin { format } = format {
            return self.update_with_plugin(change, items, format, stamp).await;
        }
        let kind = Kind::of(format).ok_or_else(|| match format {
            // RC-120-08: a RAR is only read, through UnRAR.
            ArchiveFormat::Rar => OpsError::Vfs(VfsError::RarReadOnly { path: path.clone() }),
            _ => OpsError::ArchiveNotModifiable { path: path.clone() },
        })?;
        let named = self.named(change, kind.pack_format(), items)?;
        let added: u64 = named
            .iter()
            .filter(|(member, _)| member.kind == MemberKind::File)
            .map(|(member, _)| member.size)
            .sum();
        let needed = needed_space(stamp.size, added);
        // An archive reached by a link is replaced where it lies, the link stays (RC-120-95).
        let old = real_place(long_path(path)).await;
        let dir = old.parent().unwrap_or(Path::new("/"));
        if let Some(free) = self.dst.free_space(dir).await?
            && free < needed
        {
            return Err(OpsError::NotEnoughSpace {
                path: path.clone(),
                needed,
                free,
            }
            .into());
        }
        let limits = self.archive.limits;
        let scanned = {
            let old = old.clone();
            tokio::task::spawn_blocking(move || scan(kind, &old, &limits)).await
        };
        let olds = match scanned.log_panic("ops.archive_update_scan") {
            Ok(Ok(olds)) => olds,
            Ok(Err(error)) => return Err(ops_error(error, path).into()),
            Err(_) => return Err(ops_error(panicked(), path).into()),
        };
        let mut remove: BTreeSet<u64> = change.remove.iter().copied().collect();
        let (members, merged) = self
            .settle_names(archive, format, &olds, &mut remove, named)
            .await?;
        let (members, mut added_items): (Vec<Member>, Vec<Item>) = members.into_iter().unzip();
        let temp = crate::temp_name::pack_path(&old, self.job.id);
        // A run that ended without cleaning up (a crash, an earlier process whose job numbers
        // began at 1 as well) may have left its temporary archive beside this one.
        self.remove_leftovers(&old).await;
        let job = Rewrite {
            kind,
            old: old.clone(),
            temp: temp.clone(),
            remove,
            members,
            level: u32::from(change.settings.level.min(9)),
            solid: change.settings.solid,
            limits,
            verify: change.settings.verify,
        };
        let (written, grown) = self.run_rewrite(job).await;
        let failed = match written {
            Err(error) => Some(ops_error(error, path)),
            Ok(_) => self.take_place(archive, stamp, &temp, &old).await.err(),
        };
        if let Some(error) = failed {
            remove_temp(&temp).await;
            if self.job.control.is_cancelled() {
                return Err(Step::Stop(Stop::Cancelled));
            }
            return Err(error.into());
        }
        added_items = self.without_grown(added_items, &grown);
        added_items.extend(merged);
        Ok(added_items)
    }

    /// The archive file's size and time, refusing a folder and a read-only file.
    async fn stamp(&self, archive: &VfsPath) -> Result<ArchiveStamp, Step> {
        let path = &archive.path;
        let entry = self.dst.stat(path).await?;
        if entry.is_dir_like() {
            return Err(OpsError::KindMismatch { path: path.clone() }.into());
        }
        if entry.attributes.readonly {
            return Err(OpsError::ArchiveFileReadOnly { path: path.clone() }.into());
        }
        Ok(ArchiveStamp {
            size: entry.size,
            modified: entry.modified,
        })
    }

    /// The new entries with their names inside the archive, below `change.under`; a name that is
    /// not plain is a failure of its own.
    pub(super) fn named(
        &mut self,
        change: &Change<'_>,
        format: PackFormat,
        items: &[Item],
    ) -> Result<Vec<(Member, Item)>, Step> {
        let prefix = prefix(change.under)?;
        let settings = PackSettings {
            format,
            level: change.settings.level.min(9),
            solid: change.settings.solid,
            recurse: change.settings.recurse,
            keep_paths: change.settings.keep_paths,
            store_links: change.settings.store_links,
            ..PackSettings::default()
        };
        let group = Group {
            dest: change.archive.path.clone(),
            items: items.to_vec(),
        };
        let mut named = Vec::new();
        for (mut member, item) in self.members(&group, &settings) {
            member.name = format!("{prefix}{}", member.name);
            if let Err(error) = crate::check_target(Path::new(&member.name), true) {
                let failure = Failure::new(&self.src_path(&item.path), &error);
                self.job.update(|snapshot| snapshot.failures.push(failure));
                continue;
            }
            named.push((member, item));
        }
        Ok(named)
    }

    /// The new entries whose names exist in the archive: a file asks (overwrite drops the old
    /// one, skip leaves the new one out, cancel stops), a folder merges into the folder there,
    /// a file meeting a folder (or the other way round) is a failure. Which old entries a name
    /// meets is [`met`]'s; only those of the name asked about go (RC-120-87).
    pub(super) async fn settle_names(
        &mut self,
        archive: &VfsPath,
        format: ArchiveFormat,
        olds: &[Old],
        remove: &mut BTreeSet<u64>,
        named: Vec<(Member, Item)>,
    ) -> Result<Settled, Step> {
        let mut by_name: HashMap<String, Vec<&Old>> = HashMap::new();
        for old in olds.iter().filter(|old| !remove.contains(&old.index)) {
            by_name
                .entry(old.name.to_lowercase())
                .or_default()
                .push(old);
        }
        let new: HashSet<String> = named
            .iter()
            .map(|(member, _)| member.name.clone())
            .collect();
        let mut members = Vec::with_capacity(named.len());
        let mut merged = Vec::new();
        for (member, item) in named {
            let found = met(&member.name, &by_name, &new, remove);
            if found.is_empty() {
                members.push((member, item));
                continue;
            }
            let is_dir = member.kind == MemberKind::Dir;
            if is_dir && found.iter().all(|old| old.dir) {
                merged.push(item);
                continue;
            }
            let Some(old) = found.iter().find(|old| !old.dir).filter(|_| !is_dir) else {
                let error = OpsError::KindMismatch {
                    path: PathBuf::from(&member.name),
                };
                let failure = Failure::new(&self.src_path(&item.path), &error);
                self.job.update(|snapshot| snapshot.failures.push(failure));
                continue;
            };
            let there = old_entry(old);
            let target = VfsPath::archive(archive.clone(), format, format!("/{}", old.name));
            let source = self.src_path(&item.path);
            match self
                .conflict((&source, &item.entry), (&target, &there), false)
                .await?
            {
                Decision::Overwrite => {
                    let replaced = found.iter().filter(|other| other.name == old.name);
                    remove.extend(replaced.map(|other| other.index));
                    members.push((member, item));
                }
                Decision::Cancel => return Err(Step::Stop(Stop::Cancelled)),
                // Inside an archive a new file is not renamed: it stays out.
                _ => {
                    self.job.update(|snapshot| snapshot.skipped += 1);
                }
            }
        }
        Ok((members, merged))
    }

    /// Runs the rewrite as a blocking task, its progress followed; the sources that grew while
    /// they were read.
    async fn run_rewrite(&mut self, job: Rewrite) -> (io::Result<Stats>, Vec<PathBuf>) {
        let (bytes, seen) = watch::channel(0_u64);
        let feed = match Feed::new(Arc::clone(&self.src), self.job.control.clone(), bytes) {
            Ok(feed) => feed.versioned(self.sources.clone()),
            Err(error) => return (Err(error), Vec::new()),
        };
        let grown = feed.grown();
        let joined = self
            .follow_blocking("ops.archive_update", feed, seen, move |feed| {
                rewrite(&job, feed)
            })
            .await;
        let written = match joined {
            Ok(written) => written,
            Err(_) => Err(panicked()),
        };
        (written, grown.take())
    }

    /// Puts the complete new archive `temp` in the place of `old`, which must still be as `stamp`
    /// says.
    pub(super) async fn take_place(
        &self,
        archive: &VfsPath,
        stamp: ArchiveStamp,
        temp: &Path,
        old: &Path,
    ) -> Result<(), OpsError> {
        let path = &archive.path;
        match self.stamp(archive).await {
            Ok(now) if now == stamp => {
                keep_rights(old, temp)
                    .await
                    .map_err(|error| OpsError::from_io(error, path))?;
                self.replace(archive, temp, old).await
            }
            // Another job or program changed it: the new archive is thrown away.
            _ => Err(OpsError::ArchiveChanged { path: path.clone() }),
        }
    }

    /// Removes every temporary archive an earlier update or pack of `archive` left beside it
    /// ([`crate::temp_name::pack_job`]), whatever its job number (RC-110-05, owner 2026-12-10:
    /// the next update of the archive cleans up, not the program's start) - but not that of
    /// another job of this queue that is not over (RC-130-19).
    pub(super) async fn remove_leftovers(&self, archive: &Path) {
        let Some(dir) = archive.parent().map(Path::to_path_buf) else {
            return;
        };
        let target = archive.to_path_buf();
        let listed = tokio::task::spawn_blocking(move || {
            std::fs::read_dir(&dir).map(|entries| {
                entries
                    .filter_map(Result::ok)
                    .map(|entry| entry.file_name())
                    .filter_map(|name| {
                        let job = crate::temp_name::pack_job(&target, &name)?;
                        Some((job, dir.join(name)))
                    })
                    .collect::<Vec<_>>()
            })
        })
        .await
        .log_panic("ops.archive_update_leftovers");
        match listed {
            Ok(Ok(leftovers)) => {
                for (number, leftover) in leftovers {
                    // A plugin's update numbers its second file down from the top.
                    let job = number.min(u64::MAX - number);
                    if job == self.job.id || !self.live.contains(job) {
                        remove_temp(&leftover).await;
                    }
                }
            }
            Ok(Err(error)) => tracing::warn!(
                path = %archive.display(),
                "the folder of an archive could not be listed for leftovers: {error}"
            ),
            Err(_) => {}
        }
    }

    /// Lets go of the archive and renames `temp` onto it (`old`, its long form); a file still
    /// open elsewhere after a few tries is `archive_in_use`.
    async fn replace(&self, archive: &VfsPath, temp: &Path, old: &Path) -> Result<(), OpsError> {
        if let Some(hook) = &self.archive_release {
            hook.release(archive);
        }
        let mut tries = 0;
        loop {
            match tokio::fs::rename(temp, old).await {
                Ok(()) => return Ok(()),
                Err(error) if in_use(&error) => {
                    tries += 1;
                    if tries >= REPLACE_TRIES {
                        return Err(OpsError::ArchiveInUse {
                            path: archive.path.clone(),
                        });
                    }
                    tokio::time::sleep(REPLACE_PAUSE).await;
                }
                Err(error) => return Err(OpsError::from_io(error, &archive.path)),
            }
        }
    }
}

/// Where the archive `path` lies: a link's target, else `path` itself.
pub(super) async fn real_place(path: PathBuf) -> PathBuf {
    match tokio::fs::symlink_metadata(&path).await {
        Ok(found) if found.file_type().is_symlink() => {
            tokio::fs::canonicalize(&path).await.unwrap_or(path)
        }
        _ => path,
    }
}

/// Gives the new archive `temp`, written as its owner's alone, the rights of `old` (Unix;
/// RC-120-95).
#[cfg(unix)]
async fn keep_rights(old: &Path, temp: &Path) -> io::Result<()> {
    let rights = tokio::fs::metadata(old).await?.permissions();
    tokio::fs::set_permissions(temp, rights).await
}

/// Windows gives a new file the rights of its folder.
#[cfg(not(unix))]
async fn keep_rights(_old: &Path, _temp: &Path) -> io::Result<()> {
    Ok(())
}

/// Whether renaming onto a file failed because it is open elsewhere: Windows' sharing violation
/// or access denied. Anywhere else an open file is no obstacle to a rename, and access denied
/// means what it says (a folder that may not be written to).
fn in_use(error: &io::Error) -> bool {
    /// `ERROR_SHARING_VIOLATION`, `ERROR_LOCK_VIOLATION`.
    const SHARING: [i32; 2] = [32, 33];
    cfg!(windows)
        && (error.kind() == io::ErrorKind::PermissionDenied
            || error
                .raw_os_error()
                .is_some_and(|code| SHARING.contains(&code)))
}

/// The old entries the new entry `name` meets, `by_name` holding them by their names in lower
/// case: those of exactly this name; only where there is none, those that differ from it in case.
/// Of the latter an entry another new one is named exactly like is left to that one, and one that
/// goes already (`remove`) is met no more. An archive can hold `Makefile` beside `makefile`;
/// replacing one leaves the other (RC-120-87).
fn met<'a>(
    name: &str,
    by_name: &HashMap<String, Vec<&'a Old>>,
    new: &HashSet<String>,
    remove: &BTreeSet<u64>,
) -> Vec<&'a Old> {
    let Some(found) = by_name.get(&name.to_lowercase()) else {
        return Vec::new();
    };
    let exact: Vec<&Old> = found
        .iter()
        .copied()
        .filter(|old| old.name == name)
        .collect();
    if !exact.is_empty() {
        return exact;
    }
    found
        .iter()
        .copied()
        .filter(|old| !new.contains(&old.name) && !remove.contains(&old.index))
        .collect()
}

/// An old entry as the conflict question shows it.
fn old_entry(old: &Old) -> Entry {
    let name = old.name.rsplit('/').next().unwrap_or(&old.name).to_owned();
    Entry {
        size: old.size,
        modified: old.modified,
        ..Entry::new(name, EntryKind::File)
    }
}

#[cfg(test)]
#[path = "run_tests.rs"]
mod tests;
