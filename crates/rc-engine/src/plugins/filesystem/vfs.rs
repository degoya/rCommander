//! The backend of a plugin's tree: every [`Vfs`] call as one or more calls of the contract, only
//! for what the manifest's features name (`docs/plugins.md`, "How the host maps it").
//!
//! [`TreeVfs`] comes in two: the one registered everywhere asks nobody, and its
//! [`Vfs::attended`], for the calls the person at the window made, puts the plugin's questions to
//! them. What deletes or creates a whole tree walks it here; the plugin removes a file or an empty
//! folder and makes one level.

use std::{
    path::{Path, PathBuf},
    sync::{Arc, atomic::AtomicBool},
    time::SystemTime,
};

use async_trait::async_trait;
use futures_util::future::BoxFuture;
use rc_plugin_api::filesystem;
use rc_plugin_host::{Asker, NobodyAsks};
use rc_plugin_types::Failure;
use rc_vfs::{
    Capabilities, Entry, EntryKind, FileVersions, Listed, PropertyCapabilities, PropertyChange,
    ReadStream, Result, SeekStream, SetAttributes, TreeFeatures, Vfs, VfsError, WriteMode,
    WriteStream,
};
use tokio::sync::mpsc::{self, Sender};

use super::{
    super::PLUGIN_FAILED,
    attributes::Bits,
    call::{self, Call},
    errors::{told_error, tree_error, unsupported, wire_path},
    listing::entry_of,
    pool::{Pool, Urgency},
    read::{Version, WindowReader},
    store::Store,
    write::{Onto, Spool, TreeWriter},
};

/// Batches read ahead of a receiver that is slower than the plugin.
const BATCHES_AHEAD: usize = 4;

/// Who answers the questions of a plugin during a call of the window: [`crate::Engine`]'s
/// `plugin_asker`.
pub(super) type Attend = Arc<dyn Fn() -> Arc<dyn Asker> + Send + Sync>;

/// One plugin's tree: what its manifest says and its stores.
pub(super) struct Tree {
    pub(super) plugin: String,
    pub(super) features: TreeFeatures,
    pub(super) set_mtime: bool,
    pub(super) free_space: bool,
    pub(super) case_sensitive: bool,
    pub(super) pool: Arc<Pool>,
    pub(super) attend: Attend,
}

#[derive(Clone)]
pub(super) struct TreeVfs {
    pub(super) tree: Arc<Tree>,
    /// `None`: nobody is asked.
    asker: Option<Arc<dyn Asker>>,
}

impl TreeVfs {
    pub(super) fn quiet(tree: Arc<Tree>) -> Self {
        Self { tree, asker: None }
    }

    /// Runs `work` on the next store.
    pub(super) fn start<T, W>(
        &self,
        urgency: Urgency,
        abandoned: Arc<AtomicBool>,
        work: W,
    ) -> Call<T>
    where
        T: Send + 'static,
        W: for<'a> FnOnce(
                &'a mut dyn Store,
                &'a Arc<dyn Asker>,
            ) -> BoxFuture<'a, std::result::Result<T, Failure>>
            + Send
            + 'static,
    {
        let asker = self
            .asker
            .clone()
            .unwrap_or_else(|| Arc::new(NobodyAsks) as Arc<dyn Asker>);
        call::start(&self.tree.pool, asker, urgency, abandoned, work)
    }

    /// [`Self::start`] for a call without a stream.
    pub(super) fn call<T, W>(&self, urgency: Urgency, work: W) -> Call<T>
    where
        T: Send + 'static,
        W: for<'a> FnOnce(
                &'a mut dyn Store,
                &'a Arc<dyn Asker>,
            ) -> BoxFuture<'a, std::result::Result<T, Failure>>
            + Send
            + 'static,
    {
        self.start(urgency, Arc::default(), work)
    }

    /// Refused before the plugin is called where its features do not name what is wanted.
    pub(super) fn needs(&self, has: bool, path: &Path, operation: &'static str) -> Result<()> {
        if has {
            Ok(())
        } else {
            Err(unsupported(path, operation))
        }
    }

    async fn look(&self, path: &Path) -> Result<filesystem::Entry> {
        let wire = wire_path(path)?;
        self.call(Urgency::Short, move |store, asker| {
            Box::pin(async move { store.stat(asker, &wire).await })
        })
        .await
        .map_err(|failure| tree_error(&failure, path))
    }

    /// `from` gets the name `to`; `replace` lets a file there go.
    async fn give_name(&self, from: &Path, to: &Path, replace: bool) -> Result<()> {
        self.needs(self.tree.features.rename, from, "renaming")?;
        let (old, new) = (wire_path(from)?, wire_path(to)?);
        if old == new {
            return Ok(());
        }
        if !self.tree.features.rename_folders
            && self.look(from).await?.kind == filesystem::EntryKind::Folder
        {
            return Err(unsupported(from, "renaming a folder"));
        }
        let renamed = self.call(Urgency::Short, move |store, asker| {
            Box::pin(async move { store.rename(asker, &old, &new, replace).await })
        });
        renamed.await.map_err(|failure| {
            let error = tree_error(&failure, from);
            match error {
                // What is taken is the new name.
                VfsError::AlreadyExists { .. } => VfsError::AlreadyExists {
                    path: to.to_path_buf(),
                },
                other => other,
            }
        })
    }

    async fn make_dir(&self, path: &Path) -> Result<()> {
        let wire = wire_path(path)?;
        self.call(Urgency::Short, move |store, asker| {
            Box::pin(async move { store.mkdir(asker, &wire).await })
        })
        .await
        .map_err(|failure| told_error(&failure, path))
    }

    async fn drop_dir(&self, path: &Path) -> Result<()> {
        let wire = wire_path(path)?;
        let removed = self.call(Urgency::Short, move |store, asker| {
            Box::pin(async move { store.remove_dir(asker, &wire).await })
        });
        let Err(failure) = removed.await else {
            return Ok(());
        };
        let error = tree_error(&failure, path);
        // The contract has no kind for a folder with something in it; the listing tells.
        let vague = matches!(&error, VfsError::Plugin { code, .. } if *code == PLUGIN_FAILED);
        if vague && self.shows_entries(path).await {
            return Err(VfsError::DirectoryNotEmpty {
                path: path.to_path_buf(),
            });
        }
        Err(error)
    }

    /// The folder `top` with everything in it: files as they are met, folders from the last found
    /// to the first, so each is empty by then. A link is removed, never followed.
    async fn drop_tree(&self, top: &Path) -> Result<()> {
        let mut found = vec![top.to_path_buf()];
        let mut at = 0;
        while let Some(dir) = found.get(at).cloned() {
            at += 1;
            for entry in Vfs::list(self, &dir).await? {
                let path = dir.join(&entry.name);
                if entry.kind == EntryKind::Dir {
                    found.push(path);
                } else {
                    Vfs::remove_file(self, &path).await?;
                }
            }
        }
        for dir in found.iter().rev() {
            self.drop_dir(dir).await?;
        }
        Ok(())
    }

    /// Opens `path` to be written: a taken name is refused now where the file is to be new, and
    /// once more by the plugin, which is told so too.
    async fn open_for(
        &self,
        path: &Path,
        mode: WriteMode,
        size: Option<u64>,
    ) -> Result<WriteStream> {
        let features = self.tree.features;
        self.needs(features.write, path, "writing files")?;
        let mode = match mode {
            WriteMode::CreateNew => match self.look(path).await {
                Ok(_) => {
                    return Err(VfsError::AlreadyExists {
                        path: path.to_path_buf(),
                    });
                }
                Err(VfsError::NotFound { .. }) => filesystem::WriteMode::CreateNew,
                Err(error) => return Err(error),
            },
            WriteMode::Truncate => filesystem::WriteMode::Truncate,
            WriteMode::Append => {
                self.needs(features.append, path, "continuing a file")?;
                filesystem::WriteMode::Append
            }
        };
        self.write_onto(path, Onto::Mode(mode), size).await
    }

    pub(super) async fn write_onto(
        &self,
        path: &Path,
        onto: Onto,
        size: Option<u64>,
    ) -> Result<WriteStream> {
        let wire = wire_path(path)?;
        Ok(match size {
            Some(size) => Box::new(TreeWriter::sized(self, path, wire, onto, size)),
            None => Box::new(
                Spool::new(self.clone(), path, wire, onto)
                    .await
                    .map_err(|error| VfsError::from_io(error, path))?,
            ),
        })
    }

    /// The file from `offset`, of `version` where the caller has one.
    pub(super) async fn open_from(
        &self,
        path: &Path,
        offset: u64,
        version: Option<Version>,
    ) -> Result<ReadStream> {
        let (vfs, wire) = (self.clone(), wire_path(path)?);
        let reader = WindowReader::new(vfs, path.to_path_buf(), wire, offset, version, None)
            .first()
            .await
            .map_err(|error| VfsError::from_io(error, path))?;
        Ok(Box::new(reader))
    }
}

#[async_trait]
impl Vfs for TreeVfs {
    fn capabilities(&self) -> Capabilities {
        Capabilities {
            rename_across_dirs: self.tree.features.rename,
            symlinks: true,
            case_sensitive: self.tree.case_sensitive,
            unix_mode: false,
            set_mtime: self.tree.set_mtime,
            free_space: self.tree.free_space,
        }
    }

    fn tree_features(&self) -> Option<TreeFeatures> {
        Some(self.tree.features)
    }

    fn versions(&self) -> Option<&dyn FileVersions> {
        Some(self)
    }

    fn attended(&self) -> Option<Arc<dyn Vfs>> {
        self.asker.is_none().then(|| {
            Arc::new(Self {
                tree: Arc::clone(&self.tree),
                asker: Some((self.tree.attend)()),
            }) as Arc<dyn Vfs>
        })
    }

    async fn list(&self, dir: &Path) -> Result<Vec<Entry>> {
        Ok(self.list_counted(dir).await?.entries)
    }

    async fn list_counted(&self, dir: &Path) -> Result<Listed> {
        let (sender, mut receiver) = mpsc::channel(BATCHES_AHEAD);
        let mut entries = Vec::new();
        let list = async move {
            // The channel ends with this future, and the other one with it.
            let sender = sender;
            self.list_into(dir, &sender).await
        };
        let collect = async {
            while let Some(batch) = receiver.recv().await {
                entries.extend(batch);
            }
        };
        let (listed, ()) = tokio::join!(list, collect);
        listed.map(|left_out| Listed { entries, left_out })
    }

    async fn list_batches(&self, dir: &Path, batches: Sender<Vec<Entry>>) -> Result<()> {
        self.list_into(dir, &batches).await.map(|_| ())
    }

    async fn stat(&self, path: &Path) -> Result<Entry> {
        let mut found = self.look(path).await?;
        let name = match path.file_name() {
            Some(name) => name.to_string_lossy().into_owned(),
            None => {
                // The top is a folder, whatever the plugin says of it.
                found.kind = filesystem::EntryKind::Folder;
                String::new()
            }
        };
        // The name asked for: what the plugin calls the entry is no news.
        Ok(entry_of(&found, name))
    }

    async fn open_read(&self, path: &Path) -> Result<ReadStream> {
        self.open_from(path, 0, None).await
    }

    async fn open_read_at(&self, path: &Path, offset: u64) -> Result<ReadStream> {
        self.open_from(path, offset, None).await
    }

    async fn open_read_seekable(&self, path: &Path) -> Result<SeekStream> {
        let found = self.look(path).await?;
        if found.kind == filesystem::EntryKind::Folder {
            return Err(VfsError::IsADirectory {
                path: path.to_path_buf(),
            });
        }
        // Without a size there is no end to seek from: the caller streams the file.
        let Some(size) = found.size else {
            return Err(unsupported(path, "seeking in a file of unknown size"));
        };
        let version = self.version_of_size(path, size).await?;
        let wire = wire_path(path)?;
        Ok(Box::new(WindowReader::new(
            self.clone(),
            path.to_path_buf(),
            wire,
            0,
            Some(version.map_or_else(|| Version::of(&found), Version::Known)),
            Some(size),
        )))
    }

    async fn open_write(&self, path: &Path, mode: WriteMode) -> Result<WriteStream> {
        self.open_for(path, mode, None).await
    }

    async fn open_write_sized(
        &self,
        path: &Path,
        mode: WriteMode,
        size: u64,
    ) -> Result<WriteStream> {
        self.open_for(path, mode, Some(size)).await
    }

    async fn mkdir(&self, path: &Path, recursive: bool) -> Result<()> {
        self.needs(self.tree.features.mkdir, path, "creating folders")?;
        if !recursive {
            return self.make_dir(path).await;
        }
        let mut missing: Vec<PathBuf> = Vec::new();
        for dir in path.ancestors() {
            match Vfs::stat(self, dir).await {
                Ok(entry) if entry.is_dir_like() => break,
                Ok(_) => {
                    return Err(VfsError::NotADirectory {
                        path: dir.to_path_buf(),
                    });
                }
                Err(VfsError::NotFound { .. }) => missing.push(dir.to_path_buf()),
                Err(error) => return Err(error),
            }
        }
        for dir in missing.iter().rev() {
            self.make_dir(dir).await?;
        }
        Ok(())
    }

    async fn rename(&self, from: &Path, to: &Path) -> Result<()> {
        self.give_name(from, to, true).await
    }

    async fn rename_no_replace(&self, from: &Path, to: &Path) -> Result<()> {
        self.give_name(from, to, false).await
    }

    async fn remove_file(&self, path: &Path) -> Result<()> {
        self.needs(self.tree.features.delete, path, "deleting")?;
        let wire = wire_path(path)?;
        self.call(Urgency::Short, move |store, asker| {
            Box::pin(async move { store.remove_file(asker, &wire).await })
        })
        .await
        .map_err(|failure| tree_error(&failure, path))
    }

    async fn remove_dir(&self, path: &Path, recursive: bool) -> Result<()> {
        self.needs(self.tree.features.delete, path, "deleting")?;
        if path.file_name().is_none() {
            return Err(VfsError::InvalidPath {
                path: path.to_path_buf(),
                reason: "the top of a plugin's tree is not deleted",
            });
        }
        if recursive {
            self.drop_tree(path).await
        } else {
            self.drop_dir(path).await
        }
    }

    async fn set_mtime(&self, path: &Path, modified: SystemTime) -> Result<()> {
        self.needs(self.tree.set_mtime, path, "setting the modification time")?;
        let wire = wire_path(path)?;
        let time = jiff::Timestamp::try_from(modified)
            .map(rc_update::time::rfc3339_offset)
            .map_err(|_| unsupported(path, "a time the contract cannot write"))?;
        self.call(Urgency::Short, move |store, asker| {
            Box::pin(async move { store.set_mtime(asker, &wire, &time).await })
        })
        .await
        .map_err(|failure| told_error(&failure, path))
    }

    async fn set_attributes(&self, path: &Path, change: SetAttributes) -> Result<()> {
        self.needs(change.mode.is_none(), path, "setting Unix permissions")?;
        let change = Bits {
            readonly: change.readonly,
            ..Bits::default()
        };
        self.write_attributes(path, change).await
    }

    fn property_capabilities(&self) -> PropertyCapabilities {
        PropertyCapabilities {
            windows_flags: self.tree.features.set_attributes,
            ..PropertyCapabilities::NONE
        }
    }

    async fn set_properties(&self, path: &Path, change: PropertyChange) -> Result<()> {
        self.needs(change.mode.is_none(), path, "setting Unix permissions")?;
        self.needs(change.created.is_none(), path, "setting the creation time")?;
        let bits = Bits {
            readonly: change.readonly,
            hidden: change.hidden,
            system: change.system,
            archive: change.archive,
        };
        if bits.any() {
            self.write_attributes(path, bits).await?;
        }
        if let Some(modified) = change.modified {
            self.set_mtime(path, modified).await?;
        }
        Ok(())
    }

    async fn free_space(&self, path: &Path) -> Result<Option<u64>> {
        if !self.tree.free_space {
            return Ok(None);
        }
        let wire = wire_path(path)?;
        self.call(Urgency::Short, move |store, asker| {
            Box::pin(async move { store.free_space(asker, &wire).await })
        })
        .await
        .map_err(|failure| told_error(&failure, path))
    }
}

#[cfg(test)]
#[path = "vfs_tests.rs"]
mod tests;
