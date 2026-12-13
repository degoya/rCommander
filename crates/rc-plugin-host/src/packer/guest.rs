//! The `packer` export of a component, found under the contract version its manifest names, as
//! `compare/guest.rs` finds the compare plugin's (RC-120-40).

use wasmtime::{
    Store,
    component::{Component, ComponentExportIndex, Instance, TypedFunc},
};

use crate::{
    bindings::{
        packer_world::exports::rcommander::plugin::packer as wit, rcommander::plugin::types,
    },
    runtime::{PluginStoreState, versioned},
};

/// What an export with a WIT `result<T, failure>` returns.
type Answer<T> = (Result<T, types::Failure>,);

/// The entries `extract` says failed.
pub(crate) type Failed = Vec<(u64, types::Failure)>;

/// `pack`'s parameters: the target, the base, the entries, the options.
type PackParams = (u32, Option<u32>, Vec<wit::PackEntry>, wit::PackOptions);

/// Where the functions of `interface packer` are in one component, found before instantiating.
pub(crate) struct PackerIndices {
    open: ComponentExportIndex,
    list: ComponentExportIndex,
    extract: ComponentExportIndex,
    pack: ComponentExportIndex,
    delete: ComponentExportIndex,
}

impl PackerIndices {
    /// The export `rcommander:plugin/packer@<api_version>` and each of its functions; `None` when
    /// the component is not a packer of that version.
    pub(crate) fn new(component: &Component, api_version: &str) -> Option<Self> {
        let packer =
            component.get_export_index(None, versioned("rcommander:plugin/packer", api_version))?;
        let function = |name: &str| component.get_export_index(Some(&packer), name);
        Some(Self {
            open: function("open")?,
            list: function("list")?,
            extract: function("extract")?,
            pack: function("pack")?,
            delete: function("delete")?,
        })
    }

    /// The typed functions of `instance`; an error when one has other types than the contract's.
    pub(crate) fn load(
        &self,
        store: &mut Store<PluginStoreState>,
        instance: &Instance,
    ) -> wasmtime::Result<PackerGuest> {
        Ok(PackerGuest {
            open: instance.get_typed_func(&mut *store, self.open)?,
            list: instance.get_typed_func(&mut *store, self.list)?,
            extract: instance.get_typed_func(&mut *store, self.extract)?,
            pack: instance.get_typed_func(&mut *store, self.pack)?,
            delete: instance.get_typed_func(&mut *store, self.delete)?,
        })
    }
}

/// The functions of `interface packer` in one instance.
pub(crate) struct PackerGuest {
    open: TypedFunc<(u32, Option<String>), Answer<wit::ArchiveInfo>>,
    list: TypedFunc<(), Answer<Vec<wit::ArchiveEntry>>>,
    extract: TypedFunc<(Vec<u64>,), Answer<Failed>>,
    pack: TypedFunc<PackParams, Answer<()>>,
    delete: TypedFunc<(u32, u32, Vec<u64>), Answer<()>>,
}

impl PackerGuest {
    pub(crate) async fn call_open(
        &self,
        store: &mut Store<PluginStoreState>,
        archive: u32,
        password: Option<String>,
    ) -> wasmtime::Result<Result<wit::ArchiveInfo, types::Failure>> {
        let (answer,) = self.open.call_async(store, (archive, password)).await?;
        Ok(answer)
    }

    pub(crate) async fn call_list(
        &self,
        store: &mut Store<PluginStoreState>,
    ) -> wasmtime::Result<Result<Vec<wit::ArchiveEntry>, types::Failure>> {
        let (answer,) = self.list.call_async(store, ()).await?;
        Ok(answer)
    }

    pub(crate) async fn call_extract(
        &self,
        store: &mut Store<PluginStoreState>,
        indices: Vec<u64>,
    ) -> wasmtime::Result<Result<Failed, types::Failure>> {
        let (answer,) = self.extract.call_async(store, (indices,)).await?;
        Ok(answer)
    }

    pub(crate) async fn call_pack(
        &self,
        store: &mut Store<PluginStoreState>,
        target: u32,
        base: Option<u32>,
        entries: Vec<wit::PackEntry>,
        options: wit::PackOptions,
    ) -> wasmtime::Result<Result<(), types::Failure>> {
        let (answer,) = self
            .pack
            .call_async(store, (target, base, entries, options))
            .await?;
        Ok(answer)
    }

    pub(crate) async fn call_delete(
        &self,
        store: &mut Store<PluginStoreState>,
        base: u32,
        target: u32,
        indices: Vec<u64>,
    ) -> wasmtime::Result<Result<(), types::Failure>> {
        let (answer,) = self
            .delete
            .call_async(store, (base, target, indices))
            .await?;
        Ok(answer)
    }
}
