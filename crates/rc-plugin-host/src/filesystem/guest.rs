//! The `filesystem` export of a component, found under the contract version its manifest names, as
//! `packer/guest.rs` finds a packer's (RC-120-41). A connection exports the same interface.

use wasmtime::{
    Store,
    component::{Component, ComponentExportIndex, Instance, TypedFunc},
};

use crate::{
    bindings::{
        filesystem_world::exports::rcommander::plugin::filesystem as wit, rcommander::plugin::types,
    },
    runtime::{PluginStoreState, versioned},
};

/// What an export with a WIT `result<T, failure>` returns.
type Answer<T> = (Result<T, types::Failure>,);

/// What a call came to: Wasmtime's error, else the plugin's own answer.
type Called<T> = wasmtime::Result<Result<T, types::Failure>>;

/// Where the functions of `interface filesystem` are in one component, found before instantiating.
pub(super) struct TreeIndices {
    list: ComponentExportIndex,
    stat: ComponentExportIndex,
    read: ComponentExportIndex,
    write: ComponentExportIndex,
    rename: ComponentExportIndex,
    mkdir: ComponentExportIndex,
    remove_file: ComponentExportIndex,
    remove_dir: ComponentExportIndex,
    set_mtime: ComponentExportIndex,
    set_attributes: ComponentExportIndex,
    free_space: ComponentExportIndex,
    /// A component of contract 0.10.0 or later.
    versions: Option<VersionIndices>,
}

/// Where the functions about one version of a file are (RC-130-13).
struct VersionIndices {
    stat: ComponentExportIndex,
    read: ComponentExportIndex,
    write: ComponentExportIndex,
    rename: ComponentExportIndex,
    remove: ComponentExportIndex,
}

impl TreeIndices {
    /// The export `rcommander:plugin/filesystem@<api_version>` and each of its functions; `None`
    /// when the component is not a tree of files of that version. `versions`: it is one of a
    /// contract that knows the version of a file.
    pub(super) fn new(component: &Component, api_version: &str, versions: bool) -> Option<Self> {
        let tree = component
            .get_export_index(None, versioned("rcommander:plugin/filesystem", api_version))?;
        let function = |name: &str| component.get_export_index(Some(&tree), name);
        let versions = if versions {
            Some(VersionIndices {
                stat: function("stat-version")?,
                read: function("read-version")?,
                write: function("write-version")?,
                rename: function("rename-version")?,
                remove: function("remove-version")?,
            })
        } else {
            None
        };
        Some(Self {
            list: function("list")?,
            stat: function("stat")?,
            read: function("read")?,
            write: function("write")?,
            rename: function("rename")?,
            mkdir: function("mkdir")?,
            remove_file: function("remove-file")?,
            remove_dir: function("remove-dir")?,
            set_mtime: function("set-mtime")?,
            set_attributes: function("set-attributes")?,
            free_space: function("free-space")?,
            versions,
        })
    }

    /// The typed functions of `instance`; an error when one has other types than the contract's.
    pub(super) fn load(
        &self,
        store: &mut Store<PluginStoreState>,
        instance: &Instance,
    ) -> wasmtime::Result<TreeGuest> {
        let versions = match &self.versions {
            Some(indices) => Some(VersionGuest {
                stat: instance.get_typed_func(&mut *store, indices.stat)?,
                read: instance.get_typed_func(&mut *store, indices.read)?,
                write: instance.get_typed_func(&mut *store, indices.write)?,
                rename: instance.get_typed_func(&mut *store, indices.rename)?,
                remove: instance.get_typed_func(&mut *store, indices.remove)?,
            }),
            None => None,
        };
        Ok(TreeGuest {
            list: instance.get_typed_func(&mut *store, self.list)?,
            stat: instance.get_typed_func(&mut *store, self.stat)?,
            read: instance.get_typed_func(&mut *store, self.read)?,
            write: instance.get_typed_func(&mut *store, self.write)?,
            rename: instance.get_typed_func(&mut *store, self.rename)?,
            mkdir: instance.get_typed_func(&mut *store, self.mkdir)?,
            remove_file: instance.get_typed_func(&mut *store, self.remove_file)?,
            remove_dir: instance.get_typed_func(&mut *store, self.remove_dir)?,
            set_mtime: instance.get_typed_func(&mut *store, self.set_mtime)?,
            set_attributes: instance.get_typed_func(&mut *store, self.set_attributes)?,
            free_space: instance.get_typed_func(&mut *store, self.free_space)?,
            versions,
        })
    }
}

/// The functions of `interface filesystem` in one instance.
pub(super) struct TreeGuest {
    list: TypedFunc<(String, Option<String>), Answer<wit::Listing>>,
    stat: TypedFunc<(String,), Answer<types::Entry>>,
    read: TypedFunc<(String, u64, Option<u64>, u32), Answer<()>>,
    write: TypedFunc<(String, wit::WriteMode, u32), Answer<()>>,
    rename: TypedFunc<(String, String, bool), Answer<()>>,
    mkdir: TypedFunc<(String,), Answer<()>>,
    remove_file: TypedFunc<(String,), Answer<()>>,
    remove_dir: TypedFunc<(String,), Answer<()>>,
    set_mtime: TypedFunc<(String, String), Answer<()>>,
    set_attributes: TypedFunc<(String, u32), Answer<()>>,
    free_space: TypedFunc<(String,), (Option<u64>,)>,
    /// `None` for a component built before contract 0.10.0.
    pub(super) versions: Option<VersionGuest>,
}

/// The functions about one version of a file; `version` follows the path in each.
pub(super) struct VersionGuest {
    stat: TypedFunc<(String,), Answer<Option<String>>>,
    read: TypedFunc<(String, String, u64, u64, u32), Answer<()>>,
    write: TypedFunc<(String, String, u32), Answer<()>>,
    rename: TypedFunc<(String, String, String), Answer<()>>,
    remove: TypedFunc<(String, String), Answer<()>>,
}

impl VersionGuest {
    pub(super) async fn call_stat(
        &self,
        store: &mut Store<PluginStoreState>,
        path: String,
    ) -> Called<Option<String>> {
        let (answer,) = self.stat.call_async(store, (path,)).await?;
        Ok(answer)
    }

    pub(super) async fn call_read(
        &self,
        store: &mut Store<PluginStoreState>,
        path: String,
        version: String,
        offset: u64,
        length: u64,
        out: u32,
    ) -> Called<()> {
        let (answer,) = self
            .read
            .call_async(store, (path, version, offset, length, out))
            .await?;
        Ok(answer)
    }

    pub(super) async fn call_write(
        &self,
        store: &mut Store<PluginStoreState>,
        path: String,
        version: String,
        src: u32,
    ) -> Called<()> {
        let (answer,) = self.write.call_async(store, (path, version, src)).await?;
        Ok(answer)
    }

    pub(super) async fn call_rename(
        &self,
        store: &mut Store<PluginStoreState>,
        old_path: String,
        new_path: String,
        version: String,
    ) -> Called<()> {
        let (answer,) = self
            .rename
            .call_async(store, (old_path, new_path, version))
            .await?;
        Ok(answer)
    }

    pub(super) async fn call_remove(
        &self,
        store: &mut Store<PluginStoreState>,
        path: String,
        version: String,
    ) -> Called<()> {
        let (answer,) = self.remove.call_async(store, (path, version)).await?;
        Ok(answer)
    }
}

impl TreeGuest {
    pub(super) async fn call_list(
        &self,
        store: &mut Store<PluginStoreState>,
        path: String,
        cursor: Option<String>,
    ) -> Called<wit::Listing> {
        let (answer,) = self.list.call_async(store, (path, cursor)).await?;
        Ok(answer)
    }

    pub(super) async fn call_stat(
        &self,
        store: &mut Store<PluginStoreState>,
        path: String,
    ) -> Called<types::Entry> {
        let (answer,) = self.stat.call_async(store, (path,)).await?;
        Ok(answer)
    }

    pub(super) async fn call_read(
        &self,
        store: &mut Store<PluginStoreState>,
        path: String,
        offset: u64,
        length: Option<u64>,
        out: u32,
    ) -> Called<()> {
        let (answer,) = self
            .read
            .call_async(store, (path, offset, length, out))
            .await?;
        Ok(answer)
    }

    pub(super) async fn call_write(
        &self,
        store: &mut Store<PluginStoreState>,
        path: String,
        mode: wit::WriteMode,
        src: u32,
    ) -> Called<()> {
        let (answer,) = self.write.call_async(store, (path, mode, src)).await?;
        Ok(answer)
    }

    pub(super) async fn call_rename(
        &self,
        store: &mut Store<PluginStoreState>,
        old_path: String,
        new_path: String,
        replace: bool,
    ) -> Called<()> {
        let (answer,) = self
            .rename
            .call_async(store, (old_path, new_path, replace))
            .await?;
        Ok(answer)
    }

    pub(super) async fn call_mkdir(
        &self,
        store: &mut Store<PluginStoreState>,
        path: String,
    ) -> Called<()> {
        let (answer,) = self.mkdir.call_async(store, (path,)).await?;
        Ok(answer)
    }

    pub(super) async fn call_remove_file(
        &self,
        store: &mut Store<PluginStoreState>,
        path: String,
    ) -> Called<()> {
        let (answer,) = self.remove_file.call_async(store, (path,)).await?;
        Ok(answer)
    }

    pub(super) async fn call_remove_dir(
        &self,
        store: &mut Store<PluginStoreState>,
        path: String,
    ) -> Called<()> {
        let (answer,) = self.remove_dir.call_async(store, (path,)).await?;
        Ok(answer)
    }

    pub(super) async fn call_set_mtime(
        &self,
        store: &mut Store<PluginStoreState>,
        path: String,
        modified: String,
    ) -> Called<()> {
        let (answer,) = self.set_mtime.call_async(store, (path, modified)).await?;
        Ok(answer)
    }

    pub(super) async fn call_set_attributes(
        &self,
        store: &mut Store<PluginStoreState>,
        path: String,
        attributes: u32,
    ) -> Called<()> {
        let (answer,) = self
            .set_attributes
            .call_async(store, (path, attributes))
            .await?;
        Ok(answer)
    }

    /// `free-space` answers no WIT result; made one, so every call settles alike.
    pub(super) async fn call_free_space(
        &self,
        store: &mut Store<PluginStoreState>,
        path: String,
    ) -> Called<Option<u64>> {
        let (answer,) = self.free_space.call_async(store, (path,)).await?;
        Ok(Ok(answer))
    }
}
