//! The linker of a tree of files (RC-120-41): the streams every byte-moving kind has (`host`,
//! `source`, `sink`, `settings` when granted - `crate::link`) and `ask`, under the contract version
//! the manifest names. A connection (RC-130-09) links this and then its own interfaces.

use wasmtime::component::Linker;

use crate::{
    bindings::filesystem_world::rcommander::plugin::ask,
    link::link_viewer,
    runtime::{PluginStoreState, versioned},
};

/// Links what a file system of contract `api_version` is made of. Nothing else is linked, so a
/// component importing more fails to instantiate even if it got past the import check.
pub(super) fn link_tree(
    linker: &mut Linker<PluginStoreState>,
    api_version: &str,
    settings: bool,
) -> wasmtime::Result<()> {
    // `host`, `source`, `sink` and `settings`: the interfaces of a viewer, read and written with
    // the same fuel credit per byte.
    link_viewer(linker, api_version, settings)?;
    let mut instance = linker.instance(&versioned("rcommander:plugin/ask", api_version))?;
    instance.func_wrap_async::<(ask::Prompt,), (bool,), _>(
        "confirm",
        |mut store, (question,)| {
            Box::new(async move { Ok((ask::Host::confirm(store.data_mut(), question).await,)) })
        },
    )?;
    instance.func_wrap_async::<(ask::Prompt, Vec<ask::Prompt>), (Option<u32>,), _>(
        "choice",
        |mut store, (question, options)| {
            Box::new(
                async move { Ok((ask::Host::choice(store.data_mut(), question, options).await,)) },
            )
        },
    )?;
    instance.func_wrap_async::<(ask::Prompt, Option<String>), (Option<String>,), _>(
        "text",
        |mut store, (question, default)| {
            Box::new(
                async move { Ok((ask::Host::text(store.data_mut(), question, default).await,)) },
            )
        },
    )?;
    Ok(())
}
