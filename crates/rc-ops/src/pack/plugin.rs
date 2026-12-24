//! Writing an archive with the packer plugin of its format (RC-120-40), for a pack and for an
//! archive update (`update/plugin.rs`).
//!
//! The plugin writes into the job's temporary file through the sources and the target of
//! `plugin_io.rs`; it runs as a task that is followed like the built-in writers are. It is not
//! trusted: its output is held to a size the entries make plausible and to the room on the
//! drive, a crash fails the archive, and what it wrote is listed again by a fresh store
//! (`plugin_check.rs`) before the caller puts it in anybody's place.

use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use rc_vfs::{
    ArchiveFormat, ArchiveFs, ArchiveStamp, BackendId, PluginChange, PluginFormat,
    PluginFormatInfo, PluginMember, PluginPackers, PluginWrite, VfsError,
};
use tokio::sync::watch;

use super::{
    PackFormat, PackSettings,
    follow::remove_temp,
    plugin_check::{Contents, Wanted},
    plugin_io::{Shared, Source, Sources, Target},
    write::{Member, MemberKind},
};
use crate::{
    OpsError,
    runner::{Runner, Step, Stop},
};

/// What an entry may take in an archive beside its contents and its name: headers, padding, a
/// directory at the archive's end.
const ENTRY_ROOM: u64 = 4096;

/// One archive a plugin writes.
pub(crate) struct Order {
    pub(crate) format: PluginFormat,
    /// The archive the job is about, for errors.
    pub(crate) archive: PathBuf,
    /// The temporary file, created new.
    pub(crate) temp: PathBuf,
    /// The temporary file is its owner's alone until it takes an archive's rights and place.
    pub(crate) private: bool,
    pub(crate) change: Change,
    /// The most bytes the new archive can plausibly take ([`plausible`]).
    pub(crate) needed: u64,
    /// The room on its drive, where the backend tells.
    pub(crate) free: Option<u64>,
}

/// What the plugin makes.
pub(crate) enum Change {
    Pack {
        /// The archive whose entries stay, and its size.
        base: Option<(PathBuf, u64)>,
        members: Arc<Vec<Member>>,
        level: u8,
    },
    Delete {
        base: (PathBuf, u64),
        indices: Vec<u64>,
    },
}

/// The most an archive of `base` bytes and `members` can plausibly take: everything whole, what
/// data that does not compress gains, and room for each entry's header and name.
pub(crate) fn plausible(base: u64, members: &[Member]) -> u64 {
    let data = members.iter().fold(base, |sum, member| {
        let name = member.name.len() as u64 * 2;
        sum.saturating_add(member.size)
            .saturating_add(name + ENTRY_ROOM)
    });
    data.saturating_add(data / 64).saturating_add(1 << 20)
}

/// Refuses to write `archive` in `format` from sources on `from` that the same plugin would have to
/// unpack meanwhile: an archive of the format, or one inside such an archive. The plugin runs one
/// call at a time, so its packing would wait for its own unpacking.
pub(crate) fn check_sources(
    format: PackFormat,
    from: &BackendId,
    archive: &Path,
) -> Result<(), OpsError> {
    let PackFormat::Plugin { format } = format else {
        return Ok(());
    };
    let mut at = from;
    while let BackendId::Archive {
        outer,
        format: read,
    } = at
    {
        if *read == (ArchiveFormat::Plugin { format }) {
            return Err(OpsError::PackerSameFormat {
                path: archive.to_path_buf(),
            });
        }
        at = &outer.backend;
    }
    Ok(())
}

impl Runner {
    fn packers(&self, archive: &Path) -> Result<Arc<dyn PluginPackers>, OpsError> {
        self.archive
            .plugins
            .0
            .clone()
            .ok_or_else(|| no_packer(archive))
    }

    /// The installed packer of `format`.
    pub(crate) async fn packer(
        &self,
        format: PluginFormat,
        archive: &Path,
    ) -> Result<PluginFormatInfo, OpsError> {
        let formats = self.packers(archive)?.formats().await;
        formats
            .into_iter()
            .find(|info| info.format == format)
            .ok_or_else(|| no_packer(archive))
    }

    /// The ending of an archive of `format`, without the dot: a plugin's is its manifest's.
    pub(super) async fn ending(&self, format: PackFormat) -> String {
        if let PackFormat::Plugin { format } = format
            && let Ok(info) = self.packer(format, Path::new("")).await
        {
            return info.extension;
        }
        format.extension().to_owned()
    }

    /// The archive at `path`, read by the plugin of `format`.
    pub(crate) fn plugin_archive(&self, path: &Path, format: PluginFormat) -> ArchiveFs {
        ArchiveFs::new(
            Arc::clone(&self.dst),
            path,
            ArchiveFormat::Plugin { format },
            self.archive.clone(),
        )
    }

    /// Carries out `order` up to the temporary file, complete and flushed; the files that grew
    /// while they were packed. A failure may leave the temporary file: the caller removes it.
    pub(crate) async fn write_with_plugin(&mut self, order: Order) -> Result<Vec<PathBuf>, Step> {
        let packers = self.packers(&order.archive)?;
        let (bytes, seen) = watch::channel(0_u64);
        let shared = Shared::new(self.job.control.clone(), bytes, self.sources.clone());
        let target = Target::create(&order.temp, order.private, Arc::clone(&shared))
            .await
            .map_err(|error| OpsError::from_io(error, &order.archive))?;
        let base = |(path, size): &(PathBuf, u64)| -> Arc<dyn rc_vfs::PluginSource> {
            let vfs = Arc::clone(&self.dst);
            Arc::new(Source::archive(vfs, path, *size, Arc::clone(&shared)))
        };
        let change = match &order.change {
            Change::Pack {
                base: old,
                members,
                level,
            } => PluginChange::Pack {
                base: old.as_ref().map(base),
                members: members.iter().map(plugin_member).collect(),
                sources: Box::new(Sources {
                    vfs: Arc::clone(&self.src),
                    members: Arc::clone(members),
                    guard: self.read_guard.as_ref().map(|guard| guard.on(&self.src_id)),
                    shared: Arc::clone(&shared),
                }),
                level: *level,
            },
            Change::Delete { base: old, indices } => PluginChange::Delete {
                base: base(old),
                indices: indices.clone(),
            },
        };
        let cancel = Arc::new(AtomicBool::new(false));
        let write = PluginWrite {
            change,
            target: Box::new(target),
            target_limit: order.needed.min(order.free.unwrap_or(u64::MAX)),
            cancel: Arc::clone(&cancel),
        };
        let archive = order.archive.clone();
        let running =
            tokio::spawn(async move { packers.write(order.format, &archive, write).await });
        // A cancel stops the plugin itself; the call is waited for, so nothing writes into the
        // temporary file any more when it is removed.
        let control = self.job.control.clone();
        let watching = tokio::spawn(async move {
            control.cancelled().await;
            cancel.store(true, Ordering::Relaxed);
        });
        let joined = self
            .follow("ops.pack_plugin", running, &shared.current, seen)
            .await;
        watching.abort();
        if self.job.control.is_cancelled() {
            return Err(Step::Stop(Stop::Cancelled));
        }
        if let Some(ours) = shared.trouble() {
            return Err(ours.into());
        }
        let path = order.archive;
        match (joined, order.free) {
            (Ok(Ok(_)), _) => Ok(shared.grown.take()),
            // It asked for more than the drive has.
            (Ok(Err(VfsError::ArchiveLimit { .. })), Some(free)) if free < order.needed => {
                Err(OpsError::NotEnoughSpace {
                    path,
                    needed: order.needed,
                    free,
                }
                .into())
            }
            (Ok(Err(error)), _) => Err(error.into()),
            (Err(_), _) => Err(OpsError::PackFailed { path }.into()),
        }
    }

    /// Packs `members` into the new archive `dest` through `temp` with the plugin of `format`;
    /// the files that grew. Nothing is left behind on a failure.
    pub(super) async fn pack_with_plugin(
        &mut self,
        format: PluginFormat,
        dest: &Path,
        temp: &Path,
        members: Vec<Member>,
        settings: &PackSettings,
        begun: Option<ArchiveStamp>,
    ) -> Result<Vec<PathBuf>, Step> {
        if !self.packer(format, dest).await?.pack {
            return Err(OpsError::PackerFeatureMissing {
                path: dest.to_path_buf(),
                feature: "pack",
            }
            .into());
        }
        let free = match dest.parent() {
            Some(dir) => self.dst.free_space(dir).await?,
            None => None,
        };
        let members = Arc::new(members);
        let order = Order {
            format,
            archive: dest.to_path_buf(),
            temp: temp.to_path_buf(),
            private: false,
            change: Change::Pack {
                base: None,
                members: Arc::clone(&members),
                level: settings.level.min(9),
            },
            needed: plausible(0, &members),
            free,
        };
        let wanted = Wanted::new(&members);
        let contents = Contents {
            kept: None,
            new: settings.delete_sources,
        };
        let done = self.pack_checked(order, &wanted, contents).await;
        let failed = match done {
            Ok(grown) => match self.take_name(temp, dest, settings.overwrite, begun).await {
                Ok(()) => return Ok(grown),
                Err(error) => Step::from(error),
            },
            Err(step) => step,
        };
        remove_temp(temp).await;
        if self.job.control.is_cancelled() {
            return Err(Step::Stop(Stop::Cancelled));
        }
        Err(failed)
    }

    async fn pack_checked(
        &mut self,
        order: Order,
        wanted: &Wanted<'_>,
        contents: Contents<'_>,
    ) -> Result<Vec<PathBuf>, Step> {
        let (format, archive, temp) = (order.format, order.archive.clone(), order.temp.clone());
        let mut grown = self.write_with_plugin(order).await?;
        let checked = self
            .check_written(&archive, &temp, format, wanted, contents)
            .await?;
        grown.extend(checked.grown);
        Ok(grown)
    }
}

/// Nothing installed writes this format.
fn no_packer(archive: &Path) -> OpsError {
    OpsError::Vfs(VfsError::Unsupported {
        path: archive.to_path_buf(),
        operation: "writing an archive of a plugin's format without its plugin",
    })
}

fn plugin_member(member: &Member) -> PluginMember {
    PluginMember {
        path: member.name.clone(),
        dir: member.kind == MemberKind::Dir,
        size: match member.kind {
            MemberKind::File => member.size,
            _ => 0,
        },
        modified: member.modified,
        readonly: member.readonly,
    }
}

#[cfg(test)]
#[path = "plugin_tests.rs"]
mod tests;
