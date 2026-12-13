//! The linker of the packer world (RC-120-40): the streams every byte-moving kind has (`host`,
//! `source`, `sink`, `settings` when granted - `crate::link`) and the packer's own two
//! interfaces, `entry-sinks` and `pack-sources`, under the contract version the manifest names.

use wasmtime::component::Linker;

use crate::{
    bindings::rcommander::plugin::types,
    link::link_viewer,
    runtime::{PluginStoreState, versioned},
};

/// Links what a packer of contract `api_version` is made of. Nothing else is linked, so a
/// component importing more fails to instantiate even if it got past the import check.
pub(crate) fn link_packer(
    linker: &mut Linker<PluginStoreState>,
    api_version: &str,
    settings: bool,
) -> wasmtime::Result<()> {
    // `host`, `source`, `sink` and `settings`: the interfaces of a viewer, read and written with
    // the same fuel credit per byte.
    link_viewer(linker, api_version, settings)?;
    let mut sinks = linker.instance(&versioned("rcommander:plugin/entry-sinks", api_version))?;
    sinks.func_wrap_async::<(u64,), (Result<u32, types::Failure>,), _>(
        "open",
        |mut store, (index,)| {
            Box::new(async move { Ok((store.data_mut().open_entry(index).await,)) })
        },
    )?;
    sinks.func_wrap_async::<(u32,), (Result<(), types::Failure>,), _>(
        "finish",
        |mut store, (out,)| {
            Box::new(async move { Ok((store.data_mut().finish_entry(out).await,)) })
        },
    )?;
    let mut sources = linker.instance(&versioned("rcommander:plugin/pack-sources", api_version))?;
    sources.func_wrap_async::<(u32,), (Result<u32, types::Failure>,), _>(
        "open",
        |mut store, (index,)| {
            Box::new(async move { Ok((store.data_mut().open_pack_source(index).await,)) })
        },
    )?;
    sources.func_wrap_async::<(u32,), (), _>("close", |mut store, (src,)| {
        Box::new(async move {
            store.data_mut().close_pack_source(src);
            Ok(())
        })
    })?;
    Ok(())
}
