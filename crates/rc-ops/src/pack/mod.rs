//! Packing (RC-030-04): files and folders into a new zip, 7z or tar archive, as a job.
//!
//! The sources are read through their backend's [`rc_vfs::Vfs`] like any copy; the archive is a
//! local file - the archive writers are synchronous and a 7z is written with seeks - so a pack
//! onto another backend is refused when submitted (pack locally, then copy). The writer runs as one
//! blocking task (`write.rs`) that pulls each source through the runtime and reports its bytes
//! back; pause and cancel act between two buffers there as they do in a copy.
//!
//! A panic in an archive crate (ruzstd's encoder unwraps I/O errors) never ends the app: the
//! writer runs on a blocking task, so the panic fails that archive with `pack_failed` and its
//! temporary file is removed like after any failure.
//!
//! The archive is written under a temporary name beside the target and renamed onto it only when
//! complete, so a cancelled or failed pack leaves nothing under the target's name - and an
//! overwritten archive stays whole until the new one replaces it. Without "overwrite" that rename
//! never replaces (`rename_no_replace`): an archive that took the name while the pack ran stays. With
//! it only the archive that was there as the job was submitted ([`PackTargets`]) is replaced: one
//! changed or made since, which may hold files moved into it, stays (`archive_changed`,
//! RC-130-28). With `delete_sources` the packed files are removed only after their archive is in
//! place (Total Commander's "move to archive"), each only if it is still what was packed
//! (`still.rs`); the dialog and the MCP confirmation code ask before.
//!
//! Formats: zip (deflate, levels 0 to 9, zip64 where a file needs it, UTF-8 names), 7z (LZMA2 with
//! the level as its preset, 0 stores; solid or one block per file), tar plain or compressed with
//! gzip, xz, bzip2 or zstd. The zstd encoder is ruzstd's, pure Rust, which knows two levels:
//! 0 stores, every other level is its fastest (about zstd's level 1). Times and Unix permissions
//! go into the archive where the format holds them; links are stored as links (tar, zip) or
//! packed as the file they lead to, as chosen. The format of an installed packer plugin is
//! written by the plugin (`plugin.rs`, RC-120-40): its archive is listed again before it takes
//! the target's name.

mod members;
mod place;
// The writers and the feed are shared with the archive update (`update/`, RC-110-05).
pub(crate) mod follow;
pub(crate) mod plugin;
pub(crate) mod plugin_check;
mod plugin_io;
pub(crate) mod sevenz;
mod still;
pub(crate) mod tar;
pub(crate) mod write;
pub(crate) mod zip;

use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use rc_vfs::{ArchiveStamp, BackendId, EntryKind, PluginFormat, VfsError, VfsPath, long_path};
use serde::{Deserialize, Serialize};
use tokio::sync::watch;

pub use self::place::PackTargets;
pub(crate) use self::place::check_own_archives;
use self::{
    follow::remove_temp,
    write::{Feed, Member, Spec},
};
use crate::{
    Failure, JobState, OpsError,
    runner::{Runner, Step, Stop, attempt},
    walk::{Item, tally},
    write_guard::Written,
};

/// The archive format a pack writes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PackFormat {
    #[default]
    #[serde(rename = "zip")]
    Zip,
    #[serde(rename = "7z")]
    SevenZ,
    #[serde(rename = "tar")]
    Tar,
    #[serde(rename = "tar_gz")]
    TarGz,
    #[serde(rename = "tar_xz")]
    TarXz,
    #[serde(rename = "tar_bz2")]
    TarBz2,
    #[serde(rename = "tar_zst")]
    TarZst,
    /// The format of an installed packer plugin (RC-120-40).
    #[serde(rename = "plugin")]
    Plugin { format: PluginFormat },
}

impl PackFormat {
    /// Every built-in format, in the order the dialog offers them.
    pub const ALL: [Self; 7] = [
        Self::Zip,
        Self::SevenZ,
        Self::Tar,
        Self::TarGz,
        Self::TarXz,
        Self::TarBz2,
        Self::TarZst,
    ];

    /// The file ending of an archive of this format, without the dot. A plugin's format answers
    /// its name; the ending its manifest states is in [`rc_vfs::PluginPackers::formats`].
    #[must_use]
    pub fn extension(&self) -> &str {
        match self {
            Self::Zip => "zip",
            Self::SevenZ => "7z",
            Self::Tar => "tar",
            Self::TarGz => "tar.gz",
            Self::TarXz => "tar.xz",
            Self::TarBz2 => "tar.bz2",
            Self::TarZst => "tar.zst",
            Self::Plugin { format } => format.as_str(),
        }
    }

    /// Whether the format stores links as links.
    fn stores_links(self) -> bool {
        // The plugin contract packs files and folders.
        !matches!(self, Self::SevenZ | Self::Plugin { .. })
    }
}

/// How a pack runs; the defaults are Total Commander's pack dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PackSettings {
    pub format: PackFormat,
    /// 0 stores, 9 packs hardest.
    pub level: u8,
    /// 7z: one compressed block for all files (smaller) instead of one per file.
    pub solid: bool,
    /// Folders are packed with everything inside; off packs only the files named and the
    /// folders themselves, empty.
    pub recurse: bool,
    /// Names in the archive keep their folders, relative to the sources' directory; off stores
    /// bare file names.
    pub keep_paths: bool,
    /// Each source into an archive of its own, named after it, in the directory `target`.
    pub each_own_archive: bool,
    /// Remove the packed files once their archive is complete ("move to archive").
    pub delete_sources: bool,
    /// Store links as links (tar, zip); off packs the file a link leads to.
    pub store_links: bool,
    /// Replace an archive that exists; off fails it with `already_exists`.
    pub overwrite: bool,
}

impl Default for PackSettings {
    fn default() -> Self {
        Self {
            format: PackFormat::Zip,
            level: 6,
            solid: true,
            recurse: true,
            keep_paths: true,
            each_own_archive: false,
            delete_sources: false,
            store_links: false,
            overwrite: false,
        }
    }
}

/// One archive to write: where, and the items that go in.
pub(crate) struct Group {
    pub(crate) dest: PathBuf,
    pub(crate) items: Vec<Item>,
}

/// The source an item belongs to: the first part of its path below the sources' directory.
fn top(item: &Item) -> Option<&std::ffi::OsStr> {
    item.rel.components().next().map(|part| part.as_os_str())
}

/// The archive of its own a source named `name` gets in `dir`. A listed name is untrusted: one
/// that is no plain file name, with the format's ending, is refused (RC-080-43).
fn own_archive(dir: &Path, name: &str, ending: &str) -> Result<PathBuf, OpsError> {
    let name = format!("{name}.{ending}");
    crate::check_name(&name)?;
    Ok(dir.join(name))
}

impl Runner {
    /// Packs `sources` into `target` (an archive, or a directory with `each_own_archive`).
    pub(crate) async fn pack(
        &mut self,
        sources: &[VfsPath],
        target: &VfsPath,
        settings: &PackSettings,
        there: &PackTargets,
    ) -> Result<(), Stop> {
        // What "overwrite" was said of: known before the sources are counted.
        let only = if settings.each_own_archive {
            None
        } else {
            Some(there.at(&target.path).await)
        };
        let dir = if settings.each_own_archive {
            Some(target.path.as_path())
        } else {
            target.path.parent()
        };
        if let Some(dir) = dir {
            let dst = Arc::clone(&self.dst);
            if attempt!(
                self,
                target,
                crate::copy::ensure_dir(dst.as_ref(), dir).await
            )
            .is_none()
            {
                return Ok(());
            }
        }
        let items = if settings.recurse {
            self.plan(sources).await?
        } else {
            self.plan_flat(sources).await?
        };
        // An MCP job packs no file its read guard refuses now (RC-080-42).
        let items = self.admitted(items).await?;
        let groups = if settings.each_own_archive {
            let ending = self.ending(settings.format).await;
            let mut groups: Vec<Group> = Vec::new();
            // A source whose name is refused, with what it holds: not packed, counted as done.
            let mut refused: Option<PathBuf> = None;
            for item in items {
                // A source and what it holds lie together in the plan.
                if refused
                    .as_deref()
                    .is_some_and(|rel| item.rel.starts_with(rel))
                {
                    if item.is_file() {
                        self.count_done(1, item.entry.size);
                    }
                    continue;
                }
                match groups.last_mut() {
                    Some(group) if top(&group.items[0]) == top(&item) => group.items.push(item),
                    _ => {
                        let at = self.src_path(&item.path);
                        let named = || own_archive(&target.path, &item.entry.name, &ending);
                        match attempt!(self, &at, named().map_err(Step::from)) {
                            Some(dest) => groups.push(Group {
                                dest,
                                items: vec![item],
                            }),
                            None => {
                                if item.is_file() {
                                    self.count_done(1, item.entry.size);
                                }
                                refused = Some(item.rel);
                            }
                        }
                    }
                }
            }
            groups
        } else {
            vec![Group {
                dest: target.path.clone(),
                items,
            }]
        };
        let mut packed: Vec<Item> = Vec::new();
        let mut begun = Vec::with_capacity(groups.len());
        for group in &groups {
            begun.push(match only {
                Some(begun) => begun,
                None => there.at(&group.dest).await,
            });
        }
        for (mut group, begun) in groups.into_iter().zip(begun) {
            self.checkpoint().await?;
            let at = VfsPath {
                backend: target.backend.clone(),
                path: group.dest.clone(),
            };
            let start = self.progress.bytes_done;
            let mut again = false;
            let written = attempt!(self, &at, {
                if std::mem::replace(&mut again, true) {
                    self.look_again(&mut group.items).await?;
                }
                self.progress.restart_file(start);
                match self.write_group(&group, settings, begun).await {
                    // Nobody agreed to replace what is there now: no further try is offered.
                    Err(Step::Fail(error @ OpsError::ArchiveChanged { .. })) => {
                        let failure = Failure::new(&at, &error);
                        Err(Step::Stop(Stop::Failed(Box::new(failure))))
                    }
                    done => done,
                }
            });
            self.progress.bytes_done = start;
            let (count, bytes) = tally(group.items.iter());
            self.count_done(count, bytes);
            if let Some(members) = written {
                packed.extend(members);
            }
        }
        if settings.delete_sources {
            self.delete_packed(&packed).await?;
        }
        Ok(())
    }

    /// The sources themselves, without what folders hold.
    pub(crate) async fn plan_flat(&mut self, sources: &[VfsPath]) -> Result<Vec<Item>, Stop> {
        let mut items = Vec::new();
        for source in sources {
            self.checkpoint().await?;
            let src = Arc::clone(&self.src);
            let Some(entry) = attempt!(
                self,
                source,
                src.stat(&source.path).await.map_err(Step::from)
            ) else {
                continue;
            };
            if entry.kind != EntryKind::Dir {
                self.progress.add_total(entry.size);
            }
            let rel = source
                .path
                .file_name()
                .map_or_else(|| PathBuf::from(&entry.name), PathBuf::from);
            items.push(Item {
                path: source.path.clone(),
                rel,
                entry,
            });
        }
        self.job
            .update(|snapshot| snapshot.state = JobState::Running);
        self.tick(true);
        Ok(items)
    }

    /// Writes one archive under a temporary name and renames it onto `group.dest`; the items
    /// packed. `begun` is the archive it may replace ([`PackTargets`]).
    async fn write_group(
        &mut self,
        group: &Group,
        settings: &PackSettings,
        begun: Option<ArchiveStamp>,
    ) -> Result<Vec<Item>, Step> {
        // An MCP job writes no archive where MCP never writes (`write_guard.rs`).
        self.admit_write_on(&BackendId::Local, &group.dest, Written::File)
            .await?;
        let dest = long_path(&group.dest);
        match tokio::fs::symlink_metadata(&dest).await {
            Ok(meta) if meta.is_dir() => {
                return Err(OpsError::KindMismatch {
                    path: group.dest.clone(),
                }
                .into());
            }
            Ok(_) if !settings.overwrite => {
                return Err(OpsError::Vfs(VfsError::AlreadyExists {
                    path: group.dest.clone(),
                })
                .into());
            }
            _ => {}
        }
        let (members, items): (Vec<Member>, Vec<Item>) =
            self.members(group, settings).into_iter().unzip();
        let temp = crate::temp_name::pack_path(&dest, self.job.id);
        if let PackFormat::Plugin { format } = settings.format {
            let grown = self
                .pack_with_plugin(format, &group.dest, &temp, members, settings, begun)
                .await?;
            return Ok(self.without_grown(items, &grown));
        }
        let (bytes, seen) = watch::channel(0_u64);
        let feed = Feed::new(Arc::clone(&self.src), self.job.control.clone(), bytes)
            .map_err(|error| OpsError::from_io(error, &group.dest))?
            .versioned(self.sources.clone());
        let grown = feed.grown();
        let spec = Spec {
            members,
            format: settings.format,
            level: settings.level.min(9),
            solid: settings.solid,
            temp: temp.clone(),
        };
        let joined = self
            .follow_blocking("ops.pack", feed, seen, move |feed| {
                write::write(&spec, feed)
            })
            .await;
        let written = match joined {
            Ok(written) => written,
            Err(_) => Err(write::panicked()),
        };
        let failed = match written {
            Ok(()) => self
                .take_name(&temp, &group.dest, settings.overwrite, begun)
                .await
                .err(),
            // A panic in an archive crate fails this archive; the app goes on.
            Err(error) if write::is_panic(&error) => Some(OpsError::PackFailed {
                path: group.dest.clone(),
            }),
            Err(error) => Some(OpsError::from_io(error, &group.dest)),
        };
        if let Some(error) = failed {
            remove_temp(&temp).await;
            if self.job.control.is_cancelled() {
                return Err(Step::Stop(Stop::Cancelled));
            }
            return Err(error.into());
        }
        Ok(self.without_grown(items, &grown.take()))
    }

    /// "Move to archive": the packed files go, then each folder of theirs that is left empty. A
    /// file that is not what was packed any more stays and is listed (`still.rs`, RC-130-22).
    pub(crate) async fn delete_packed(&mut self, packed: &[Item]) -> Result<(), Stop> {
        let mut listing = None;
        for item in packed.iter().filter(|item| item.is_file()) {
            self.checkpoint().await?;
            let at = self.src_path(&item.path);
            let removed = attempt!(self, &at, self.remove_packed(item, &mut listing).await);
            if removed == Some(false) {
                let error = OpsError::SourceChanged {
                    path: item.path.clone(),
                };
                let failure = Failure::new(&at, &error);
                self.job.update(|snapshot| snapshot.failures.push(failure));
            }
        }
        let src = Arc::clone(&self.src);
        let mut dirs: Vec<&Item> = packed.iter().filter(|item| !item.is_file()).collect();
        dirs.sort_by_key(|item| std::cmp::Reverse(item.path.components().count()));
        for dir in dirs {
            match src.remove_dir(&dir.path, false).await {
                Ok(()) | Err(VfsError::DirectoryNotEmpty { .. } | VfsError::NotFound { .. }) => {}
                Err(error) => {
                    let failure = Failure::new(&self.src_path(&dir.path), &error.into());
                    self.job.update(|snapshot| snapshot.failures.push(failure));
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "mod_tests.rs"]
mod tests;
