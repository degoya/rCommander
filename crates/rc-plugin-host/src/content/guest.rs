//! The `content` export of a component, found under the contract version its manifest names, as
//! `compare/guest.rs` finds the compare plugin's (RC-120-42).

use wasmtime::{
    Store,
    component::{Component, ComponentExportIndex, Instance, TypedFunc},
};

use crate::{
    bindings::content_world::exports::rcommander::plugin::content as wit,
    runtime::{PluginStoreState, versioned},
};

/// `get`'s parameters: the source, the wanted (field, unit) pairs, `slow-allowed`.
type GetParams = (u32, Vec<(u32, u32)>, bool);

/// Where `fields` and `get` are in one component, found before instantiating.
pub(crate) struct ContentIndices {
    fields: ComponentExportIndex,
    get: ComponentExportIndex,
}

impl ContentIndices {
    /// The export `rcommander:plugin/content@<api_version>` and its functions; `None` when the
    /// component is not a content plugin of that version.
    pub(crate) fn new(component: &Component, api_version: &str) -> Option<Self> {
        let content = component
            .get_export_index(None, versioned("rcommander:plugin/content", api_version))?;
        let function = |name: &str| component.get_export_index(Some(&content), name);
        Some(Self {
            fields: function("fields")?,
            get: function("get")?,
        })
    }

    /// The typed functions of `instance`; an error when one has other types than the contract's.
    pub(crate) fn load(
        &self,
        store: &mut Store<PluginStoreState>,
        instance: &Instance,
    ) -> wasmtime::Result<ContentGuest> {
        Ok(ContentGuest {
            fields: instance.get_typed_func(&mut *store, self.fields)?,
            get: instance.get_typed_func(&mut *store, self.get)?,
        })
    }
}

/// `fields` and `get` in one instance.
pub(crate) struct ContentGuest {
    fields: TypedFunc<(), (Vec<wit::Field>,)>,
    get: TypedFunc<GetParams, (Vec<wit::Answer>,)>,
}

impl ContentGuest {
    pub(crate) async fn call_fields(
        &self,
        store: &mut Store<PluginStoreState>,
    ) -> wasmtime::Result<Vec<wit::Field>> {
        let (fields,) = self.fields.call_async(store, ()).await?;
        Ok(fields)
    }

    pub(crate) async fn call_get(
        &self,
        store: &mut Store<PluginStoreState>,
        src: u32,
        wanted: Vec<(u32, u32)>,
        slow_allowed: bool,
    ) -> wasmtime::Result<Vec<wit::Answer>> {
        let (answers,) = self
            .get
            .call_async(store, (src, wanted, slow_allowed))
            .await?;
        Ok(answers)
    }
}
