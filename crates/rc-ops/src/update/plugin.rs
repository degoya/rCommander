//! Changing an archive of a packer plugin's format (RC-120-40): the frame of every update
//! (`run.rs`) - the old archive stays byte for byte until the new one took its place - around
//! what the plugin writes (`pack/plugin.rs`).
//!
//! The plugin's manifest says what it can: `modify` adds, `delete` removes; without the feature
//! the update is refused (`packer_feature_missing`). Replacing an entry is both, one after the
//! other over a second temporary file, since the plugin adds behind what it keeps. The new
//! archive is listed again whatever `archive.verify_after_update` says; with it, the contents of
//! every kept and every new entry are read back - how many kept ones could not be is a note
//! (`archive_unchecked`) -, and before a move removes its sources those of
//! the new ones always are.

use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    sync::Arc,
};

use rc_vfs::{
    ArchiveFormat, ArchiveFs, ArchiveStamp, PluginEntryKind, PluginFormat, PluginItem, VfsError,
    long_path,
};

use super::{Change, Old, needed_space, normalize, place::real_place};
use crate::{
    Failure, OpsError, PackFormat,
    pack::{
        follow::remove_temp,
        plugin::{Change as Write, Order, check_sources, plausible},
        plugin_check::{Checked, Contents, Wanted},
        write::Member,
    },
    runner::{Runner, Step, Stop},
    temp_name::pack_path,
    walk::Item,
};

/// One update a plugin carries out: what goes, what comes, and where.
struct Rewrite<'a> {
    format: PluginFormat,
    /// The archive as the job names it, for errors.
    archive: &'a Path,
    /// The archive file as it is.
    old: &'a Path,
    size: u64,
    items: &'a [PluginItem],
    remove: &'a BTreeSet<u64>,
    members: Arc<Vec<Member>>,
    level: u8,
    free: Option<u64>,
}

impl Runner {
    /// One try at the update of an archive of the plugin format `format`; the items added (and
    /// the folders merged), for a move.
    pub(super) async fn update_with_plugin(
        &mut self,
        change: &Change<'_>,
        items: &[Item],
        format: PluginFormat,
        stamp: ArchiveStamp,
    ) -> Result<Vec<Item>, Step> {
        let archive = change.archive;
        let path = &archive.path;
        let can = self.packer(format, path).await?;
        let lacks = |feature| OpsError::PackerFeatureMissing {
            path: path.clone(),
            feature,
        };
        if !change.add.is_empty() && !can.modify {
            return Err(lacks("modify").into());
        }
        if !change.remove.is_empty() && !can.delete {
            return Err(lacks("delete").into());
        }
        let pack_format = PackFormat::Plugin { format };
        if let Err(error) = check_sources(pack_format, &self.src_id, path) {
            // No further try would find other sources.
            let failure = Failure::new(archive, &error);
            return Err(Step::Stop(Stop::Failed(Box::new(failure))));
        }
        let named = self.named(change, pack_format, items)?;
        let old = real_place(long_path(path)).await;
        let reader = self.plugin_archive(&old, format);
        let listed = self.old_items(&reader, path).await?;
        let mut remove: BTreeSet<u64> = change.remove.iter().copied().collect();
        if remove
            .last()
            .is_some_and(|last| *last >= listed.len() as u64)
        {
            // Not the archive the entries were chosen in.
            return Err(OpsError::ArchiveChanged { path: path.clone() }.into());
        }
        let olds: Vec<Old> = listed.iter().map(old_entry).collect();
        let named_format = ArchiveFormat::Plugin { format };
        let (members, merged) = self
            .settle_names(archive, named_format, &olds, &mut remove, named)
            .await?;
        if !remove.is_empty() && !can.delete {
            // A name to replace: the old entry would have to go.
            return Err(lacks("delete").into());
        }
        if members.is_empty() && remove.is_empty() {
            return Ok(merged);
        }
        let (members, mut added): (Vec<Member>, Vec<Item>) = members.into_iter().unzip();
        let members = Arc::new(members);
        let free = self.room(path, &old, stamp.size, &members, &remove).await?;
        self.remove_leftovers(&old).await;
        let temp = pack_path(&old, self.job.id);
        let rewrite = Rewrite {
            format,
            archive: path,
            old: &old,
            size: stamp.size,
            items: &listed,
            remove: &remove,
            members: Arc::clone(&members),
            level: change.settings.level.min(9),
            free,
        };
        let contents = Contents {
            kept: change.settings.verify.then_some(&reader),
            new: change.settings.verify || change.settings.delete_sources,
        };
        let done = self.rewrite_with_plugin(&rewrite, &temp, contents).await;
        // The old archive is let go of before it is replaced.
        reader.close_sessions();
        let failed = match done {
            Ok(checked) => match self.take_place(archive, stamp, &temp, &old).await {
                Ok(()) => {
                    added = self.without_grown(added, &checked.grown);
                    if checked.unread > 0 {
                        let error = OpsError::ArchiveUnchecked {
                            path: path.clone(),
                            entries: checked.unread,
                        };
                        let note = Failure::new(archive, &error);
                        self.job.update(|snapshot| snapshot.failures.push(note));
                    }
                    added.extend(merged);
                    return Ok(added);
                }
                Err(error) => Step::from(error),
            },
            Err(step) => step,
        };
        remove_temp(&temp).await;
        if self.job.control.is_cancelled() {
            return Err(Step::Stop(Stop::Cancelled));
        }
        Err(failed)
    }

    /// The entries of the old archive; one that holds an encrypted entry is not changed.
    async fn old_items(
        &mut self,
        reader: &ArchiveFs,
        path: &Path,
    ) -> Result<Vec<PluginItem>, Step> {
        let control = self.job.control.clone();
        let encrypted = || OpsError::ArchiveEncrypted {
            path: path.to_path_buf(),
        };
        match control.or_cancel(reader.plugin_items()).await? {
            Ok(items) if items.iter().any(|item| item.encrypted) => Err(encrypted().into()),
            Ok(items) => Ok(items),
            Err(VfsError::PasswordRequired { .. } | VfsError::PasswordWrong { .. }) => {
                Err(encrypted().into())
            }
            Err(error) => Err(error.into()),
        }
    }

    /// The free room on the archive's drive, where the backend tells; refused when the new
    /// archive - and, for a replaced entry, the one between - would not fit beside the old one.
    async fn room(
        &self,
        path: &Path,
        old: &Path,
        size: u64,
        members: &[Member],
        remove: &BTreeSet<u64>,
    ) -> Result<Option<u64>, Step> {
        let added = members
            .iter()
            .fold(0_u64, |sum, member| sum.saturating_add(member.size));
        let mut needed = needed_space(size, added);
        if !remove.is_empty() && !members.is_empty() {
            needed = needed.saturating_add(size);
        }
        let dir = old.parent().unwrap_or(Path::new("/"));
        let free = self.dst.free_space(dir).await?;
        match free {
            Some(free) if free < needed => Err(OpsError::NotEnoughSpace {
                path: path.to_path_buf(),
                needed,
                free,
            }
            .into()),
            free => Ok(free),
        }
    }

    /// Writes the new archive into `temp` and checks it.
    async fn rewrite_with_plugin(
        &mut self,
        rewrite: &Rewrite<'_>,
        temp: &Path,
        contents: Contents<'_>,
    ) -> Result<Checked, Step> {
        let whole = (rewrite.old.to_path_buf(), rewrite.size);
        let grown = if rewrite.remove.is_empty() {
            self.plugin_add(rewrite, whole, temp).await?
        } else if rewrite.members.is_empty() {
            self.plugin_remove(rewrite, whole, temp).await?;
            Vec::new()
        } else {
            // Named like this archive's other temporary files, so a later update clears away
            // what a crash leaves (`remove_leftovers`); no job has such a number.
            let between = pack_path(rewrite.old, u64::MAX - self.job.id);
            let added = self.replace_entries(rewrite, whole, &between, temp).await;
            remove_temp(&between).await;
            added?
        };
        let kept = rewrite
            .items
            .iter()
            .filter(|item| !rewrite.remove.contains(&item.index));
        let wanted = Wanted::kept(kept).and(&rewrite.members);
        let mut checked = self
            .check_written(rewrite.archive, temp, rewrite.format, &wanted, contents)
            .await?;
        checked.grown.extend(grown);
        Ok(checked)
    }

    /// Removes into `between`, then adds from there into `temp`.
    async fn replace_entries(
        &mut self,
        rewrite: &Rewrite<'_>,
        whole: (PathBuf, u64),
        between: &Path,
        temp: &Path,
    ) -> Result<Vec<PathBuf>, Step> {
        self.plugin_remove(rewrite, whole, between).await?;
        let size = self.dst.stat(between).await?.size;
        self.plugin_add(rewrite, (between.to_path_buf(), size), temp)
            .await
    }

    async fn plugin_add(
        &mut self,
        rewrite: &Rewrite<'_>,
        base: (PathBuf, u64),
        temp: &Path,
    ) -> Result<Vec<PathBuf>, Step> {
        let needed = plausible(base.1, &rewrite.members);
        let change = Write::Pack {
            base: Some(base),
            members: Arc::clone(&rewrite.members),
            level: rewrite.level,
        };
        self.write_with_plugin(order(rewrite, temp, change, needed))
            .await
    }

    async fn plugin_remove(
        &mut self,
        rewrite: &Rewrite<'_>,
        base: (PathBuf, u64),
        temp: &Path,
    ) -> Result<(), Step> {
        let needed = plausible(base.1, &[]);
        let change = Write::Delete {
            base,
            indices: rewrite.remove.iter().copied().collect(),
        };
        self.write_with_plugin(order(rewrite, temp, change, needed))
            .await
            .map(drop)
    }
}

fn order(rewrite: &Rewrite<'_>, temp: &Path, change: Write, needed: u64) -> Order {
    Order {
        format: rewrite.format,
        archive: rewrite.archive.to_path_buf(),
        temp: temp.to_path_buf(),
        private: true,
        change,
        needed,
        free: rewrite.free,
    }
}

/// An entry of the old archive as the names of the new ones are settled against it.
fn old_entry(item: &PluginItem) -> Old {
    Old {
        index: item.index,
        name: normalize(&item.name),
        dir: item.kind == PluginEntryKind::Dir,
        size: item.size.unwrap_or(0),
        modified: item.modified,
    }
}
