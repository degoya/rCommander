//! Packer plugins behind the archive backend (RC-120-40): the engine's side of
//! [`rc_vfs::PluginPackers`], over the installed, enabled packers.
//!
//! `rc-vfs` asks two things. Which plugin claims a file no built-in format does - answered from
//! the manifests' `[match]` alone, without running a plugin - and the archive opened by the
//! plugin of a format: the file handed over as a source on whatever backend it lies on, the
//! listing and each entry's bytes handed back. What the plugin answers is decided upon by the
//! backend as a zip's is (`rc_vfs::archive`); nothing here trusts a name or a size.
//!
//! The installed packers are listed once and a built plugin is kept by its format - compiled
//! once, asked for every archive of its format - until the plugins change
//! (`EngineEvent::PluginsChanged`, [`PackerDesk::forget`]): a plugin switched off or removed is
//! not found again at the next archive opened.

use std::{
    collections::BTreeMap,
    io,
    path::Path,
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::SystemTime,
};

use async_trait::async_trait;
use rc_plugin_api::packer::{ArchiveEntry, EntryKind};
use rc_plugin_host::{
    EntrySinks, InstalledPlugin, MatchSection, PackerOptions, PackerPlugin, PackerSession,
    PluginType, SinkWriter, SourceReader, codes,
};
use rc_plugin_types::{Failure, FailureKind};
use rc_vfs::{
    ArchiveLimits, ArchivePassword, PluginArchive, PluginEntry, PluginEntryKind, PluginEntryOut,
    PluginFormat, PluginPackers, PluginSlot, Vfs, VfsError,
};

use super::{PLUGIN_FAILED, PluginSettings, streams::WindowSource};
use crate::recover::{LockOrRecover as _, LogPanic as _};
use crate::{
    Engine, Inner,
    plugin_admin::PluginBase,
    viewer::{FileWindow, secret},
};

/// Bytes of a file's head searched for a private key: such a file is no archive for a plugin.
const KEY_HEAD_BYTES: usize = 4096;
/// The most leading bytes read to match a file against the manifests' magic.
const MAX_HEAD_BYTES: usize = 64 * 1024;
/// The Windows attribute bits of the contract's `entry.attributes`.
const READ_ONLY: u32 = 0x1;
const HIDDEN: u32 = 0x2;

/// A packer built from its package, kept while the package stays the one installed.
struct Built {
    id: String,
    version: String,
    plugin: Arc<PackerPlugin>,
}

/// The packers the engine knows: the installed, enabled ones as listed last, and those built so
/// far by format.
#[derive(Default)]
pub(crate) struct PackerDesk {
    installed: Mutex<Option<Arc<Vec<InstalledPlugin>>>>,
    built: Mutex<BTreeMap<String, Built>>,
    /// Counts the changes of the plugins, so a listing begun before one is not kept after it.
    changes: AtomicU64,
}

impl PackerDesk {
    /// The plugins changed: the next archive lists and builds them anew.
    pub(crate) fn forget(&self) {
        self.changes.fetch_add(1, Ordering::Relaxed);
        *self.installed.lock_or_recover("packers.installed") = None;
        self.built.lock_or_recover("packers.built").clear();
    }
}

/// The engine as `rc-vfs` asks it for packer plugins. It holds the engine weakly: the archive
/// settings it sits in belong to the engine's own queue.
struct Packers(Weak<Inner>);

impl Engine {
    /// What an archive backend opens plugin formats with: [`rc_vfs::ArchiveSettings::plugins`].
    pub(crate) fn packer_slot(&self) -> PluginSlot {
        PluginSlot(Some(Arc::new(Packers(Arc::downgrade(&self.inner)))))
    }

    /// The installed, enabled packers; none while `plugins.enabled` is off. Listed - every
    /// package verified - once, then kept until the plugins change.
    async fn packers(&self) -> Arc<Vec<InstalledPlugin>> {
        if !PluginSettings::read(self.db().ok()).await.enabled {
            return Arc::default();
        }
        let desk = &self.inner.archives.packers;
        let kept = desk.installed.lock_or_recover("packers.installed").clone();
        if let Some(kept) = kept {
            return kept;
        }
        let before = desk.changes.load(Ordering::Relaxed);
        let listed = Arc::new(self.installed_of(PluginType::Packer).await);
        // Not before the engine knows its plugin folder: that listing says nothing.
        if self.plugins_data_dir().is_some() && desk.changes.load(Ordering::Relaxed) == before {
            *desk.installed.lock_or_recover("packers.installed") = Some(Arc::clone(&listed));
        }
        listed
    }

    /// Whether an installed packer claims the file `name` by its name or extension: Enter opens
    /// it as an archive, as it opens a zip (`file.open`).
    pub(crate) async fn packer_opens(&self, name: &str) -> bool {
        self.packers()
            .await
            .iter()
            .any(|package| package.manifest.matching.matches(name, &[], 0))
    }

    /// What the installed, enabled packers claim: which files a search looks into besides those
    /// of the built-in formats.
    pub(crate) async fn packer_claims(&self) -> Vec<MatchSection> {
        self.packers()
            .await
            .iter()
            .map(|package| package.manifest.matching.clone())
            .collect()
    }

    /// The installed, enabled packer of `format`, built; `None` when there is none, or it cannot
    /// be built (logged).
    async fn packer_of(&self, format: &str) -> Option<Arc<PackerPlugin>> {
        let packers = self.packers().await;
        let at = packers
            .iter()
            .position(|package| format_of(package) == Some(format))?;
        let package = &packers[at];
        let desk = &self.inner.archives.packers;
        let kept = desk
            .built
            .lock_or_recover("packers.built")
            .get(format)
            .filter(|built| {
                built.id == package.manifest.id && built.version == package.manifest.version
            })
            .map(|built| Arc::clone(&built.plugin));
        if let Some(plugin) = kept {
            return Some(plugin);
        }
        let PluginBase {
            log,
            health,
            settings,
        } = self.plugin_base_options(&package.manifest).await;
        let options = PackerOptions {
            log,
            health,
            settings,
        };
        let (id, version) = (
            package.manifest.id.clone(),
            package.manifest.version.clone(),
        );
        // The component's bytes stay where they are listed.
        let listed = Arc::clone(&packers);
        let built = tokio::task::spawn_blocking(move || {
            let package = &listed[at];
            PackerPlugin::new(&package.manifest, &package.component, options)
        })
        .await
        .log_panic("engine.packer_plugin_build");
        let plugin = match built {
            Ok(Ok(plugin)) => Arc::new(plugin),
            Ok(Err(failure)) => {
                tracing::warn!(plugin = %id, code = ?failure.code(), "a packer plugin could not be built");
                return None;
            }
            Err(_) => return None,
        };
        desk.built.lock_or_recover("packers.built").insert(
            format.to_owned(),
            Built {
                id,
                version,
                plugin: Arc::clone(&plugin),
            },
        );
        Some(plugin)
    }
}

/// `[packer] format` of an installed packer.
fn format_of(package: &InstalledPlugin) -> Option<&str> {
    package
        .manifest
        .packer
        .as_ref()
        .map(|packer| packer.format.as_str())
}

fn no_plugin(path: &Path) -> VfsError {
    VfsError::Unsupported {
        path: path.to_path_buf(),
        operation: "reading an archive of a plugin's format without its plugin",
    }
}

/// A plugin's failure as the archive backend reports it. `with_password`: one was given, so a
/// refusal over it means it did not fit.
fn vfs_error(failure: &Failure, path: &Path, with_password: bool) -> VfsError {
    let path = path.to_path_buf();
    let code = failure.code();
    if failure.kind == FailureKind::WrongPassword {
        return if with_password {
            VfsError::PasswordWrong { path }
        } else {
            VfsError::PasswordRequired { path }
        };
    }
    if failure.kind == FailureKind::Cancelled || code == Some(codes::PLUGIN_CANCELLED) {
        return VfsError::Cancelled { path };
    }
    if code == Some(codes::PLUGIN_ARCHIVE_TOO_LARGE) {
        return VfsError::ArchiveLimit {
            path,
            limit: "entry count",
        };
    }
    if code == Some(codes::PLUGIN_OUTPUT_TOO_LARGE) {
        return VfsError::ArchiveLimit {
            path,
            limit: "entry larger than its stated size",
        };
    }
    // The host's own codes say what happened; a plugin's own words are its text, not ours.
    let named = code
        .filter(|code| code.starts_with("plugin_"))
        .unwrap_or(PLUGIN_FAILED);
    match failure.kind {
        FailureKind::BadData => VfsError::ArchiveDamaged {
            path,
            reason: named.to_owned(),
        },
        FailureKind::NotSupported => VfsError::Unsupported {
            path,
            operation: "this operation of the archive's plugin",
        },
        _ => VfsError::Io {
            path,
            source: io::Error::other(format!("the archive's plugin failed ({named})")),
        },
    }
}

/// A listed entry as the archive backend takes it; its name and sizes are judged there.
fn listed(listed: ArchiveEntry) -> PluginEntry {
    let entry = listed.entry;
    PluginEntry {
        folder: listed.folder,
        name: entry.name,
        kind: match entry.kind {
            EntryKind::File => PluginEntryKind::File,
            EntryKind::Folder => PluginEntryKind::Dir,
            EntryKind::Link => PluginEntryKind::Link,
        },
        size: entry.size,
        packed: listed.packed,
        modified: entry
            .modified
            .as_deref()
            .and_then(|text| text.parse::<jiff::Timestamp>().ok())
            .and_then(system_time),
        readonly: entry.attributes & READ_ONLY != 0,
        hidden: entry.attributes & HIDDEN != 0,
        encrypted: listed.encrypted,
    }
}

/// `stamp` as a `SystemTime`; `None` before 1970, which no archive entry needs.
fn system_time(stamp: jiff::Timestamp) -> Option<SystemTime> {
    let since = std::time::Duration::from_nanos(u64::try_from(stamp.as_nanosecond()).ok()?);
    SystemTime::UNIX_EPOCH.checked_add(since)
}

#[async_trait]
impl PluginPackers for Packers {
    async fn claims(
        &self,
        outer: &Arc<dyn Vfs>,
        archive: &Path,
    ) -> Result<Option<PluginFormat>, VfsError> {
        let Some(inner) = self.0.upgrade() else {
            return Ok(None);
        };
        let installed = Engine { inner }.packers().await;
        if installed.is_empty() {
            return Ok(None);
        }
        let Some(name) = archive.file_name().map(|name| name.to_string_lossy()) else {
            return Ok(None);
        };
        let window = FileWindow::open(Arc::clone(outer), archive).await?;
        let size = window.size();
        let wanted = installed
            .iter()
            .map(|package| package.manifest.matching.head_length())
            .fold(KEY_HEAD_BYTES, usize::max)
            .min(MAX_HEAD_BYTES);
        let length = usize::try_from(size).map_or(wanted, |size| size.min(wanted));
        let head = window.read_uncached(0, length).await?;
        // A key file is handed to no plugin, whatever its name claims (docs/plugins.md,
        // decision 8).
        if secret::has_private_key(&head[..head.len().min(KEY_HEAD_BYTES)]) {
            return Ok(None);
        }
        Ok(installed
            .iter()
            .find(|package| package.manifest.matching.matches(&name, &head, size))
            .and_then(format_of)
            .and_then(PluginFormat::new))
    }

    async fn open(
        &self,
        format: PluginFormat,
        outer: Arc<dyn Vfs>,
        archive: &Path,
        password: Option<&ArchivePassword>,
        limits: &ArchiveLimits,
    ) -> Result<Box<dyn PluginArchive>, VfsError> {
        let Some(inner) = self.0.upgrade() else {
            return Err(no_plugin(archive));
        };
        let engine = Engine { inner };
        let Some(plugin) = engine.packer_of(format.as_str()).await else {
            return Err(no_plugin(archive));
        };
        let name = archive
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let window = Arc::new(FileWindow::open(outer, archive).await?);
        let source: Arc<dyn SourceReader> = Arc::new(WindowSource::new(window, &name));
        let with_password = password.is_some();
        let opened = Box::pin(plugin.open(
            source,
            password.map(ArchivePassword::expose),
            limits.max_entries,
            Arc::new(AtomicBool::new(false)),
        ))
        .await;
        match opened {
            Ok(session) => Ok(Box::new(Opened {
                session,
                path: archive.to_path_buf(),
                with_password,
            })),
            Err(failure) => Err(vfs_error(&failure, archive, with_password)),
        }
    }
}

/// One archive a packer opened.
struct Opened {
    session: PackerSession,
    path: std::path::PathBuf,
    with_password: bool,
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

#[cfg(test)]
#[path = "packer_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "packer_archive_tests.rs"]
mod archive_tests;
