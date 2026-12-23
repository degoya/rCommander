//! Generated bindings for `rcommander:plugin@0.10.0`: the records and the host traits.
//!
//! As rDownloader's `crates/rd-plugin-host/src/component.rs` and `extension/bindings.rs` at commit
//! 26c8592a6 generate them: async imports and exports. One `bindgen!` per world; the secrets world
//! (RC-100-33) maps `types`, `host` and `settings` onto the viewer's modules (`with: { ... }`), so
//! a `failure` is one type across every world and the host functions in `host_impls.rs` are
//! written once. The generated linker and export lookup name the current version alone, so
//! `link.rs`, `viewer/guest.rs`, `secrets/guest.rs` and `inventory/guest.rs` do both under the
//! manifest's version instead (RC-100-14). The inventory world (RC-100-39) maps `http` onto the
//! secrets world's as well; the compare world (RC-100-41) `source` onto the viewer's; the packer
//! world (RC-120-40) `source` and `sink` likewise, with `entry-sinks` and `pack-sources` its own;
//! the content world (RC-120-42) as the compare world; the file-system world (RC-120-41) as the
//! packer's, with `ask` its own. A connection (RC-130-09) exports the same `filesystem` interface.

wasmtime::component::bindgen!({
    path: "../rc-plugin-api/wit",
    world: "viewer-plugin",
    imports: { default: async },
    exports: { default: async },
});

/// The secrets world's own interfaces: `http` and the `secrets` export.
pub(crate) mod secrets_world {
    wasmtime::component::bindgen!({
        path: "../rc-plugin-api/wit",
        world: "secrets-plugin",
        imports: { default: async },
        exports: { default: async },
        with: {
            "rcommander:plugin/types": crate::bindings::rcommander::plugin::types,
            "rcommander:plugin/host": crate::bindings::rcommander::plugin::host,
            "rcommander:plugin/settings": crate::bindings::rcommander::plugin::settings,
        },
    });
}

/// The inventory world's own interface: the `inventory` export (RC-100-39).
pub(crate) mod inventory_world {
    wasmtime::component::bindgen!({
        path: "../rc-plugin-api/wit",
        world: "inventory-plugin",
        imports: { default: async },
        exports: { default: async },
        with: {
            "rcommander:plugin/types": crate::bindings::rcommander::plugin::types,
            "rcommander:plugin/host": crate::bindings::rcommander::plugin::host,
            "rcommander:plugin/settings": crate::bindings::rcommander::plugin::settings,
            "rcommander:plugin/http": crate::bindings::secrets_world::rcommander::plugin::http,
        },
    });
}

/// The compare world's own interface: the `compare` export (RC-100-41).
pub(crate) mod compare_world {
    wasmtime::component::bindgen!({
        path: "../rc-plugin-api/wit",
        world: "compare-plugin",
        imports: { default: async },
        exports: { default: async },
        with: {
            "rcommander:plugin/types": crate::bindings::rcommander::plugin::types,
            "rcommander:plugin/host": crate::bindings::rcommander::plugin::host,
            "rcommander:plugin/source": crate::bindings::rcommander::plugin::source,
            "rcommander:plugin/settings": crate::bindings::rcommander::plugin::settings,
        },
    });
}

/// The packer world's own interfaces: `entry-sinks`, `pack-sources` and the `packer` export
/// (RC-120-40).
pub(crate) mod packer_world {
    wasmtime::component::bindgen!({
        path: "../rc-plugin-api/wit",
        world: "packer-plugin",
        imports: { default: async },
        exports: { default: async },
        with: {
            "rcommander:plugin/types": crate::bindings::rcommander::plugin::types,
            "rcommander:plugin/host": crate::bindings::rcommander::plugin::host,
            "rcommander:plugin/source": crate::bindings::rcommander::plugin::source,
            "rcommander:plugin/sink": crate::bindings::rcommander::plugin::sink,
            "rcommander:plugin/settings": crate::bindings::rcommander::plugin::settings,
        },
    });
}

/// The content world's own interface: the `content` export (RC-120-42).
pub(crate) mod content_world {
    wasmtime::component::bindgen!({
        path: "../rc-plugin-api/wit",
        world: "content-plugin",
        imports: { default: async },
        exports: { default: async },
        with: {
            "rcommander:plugin/types": crate::bindings::rcommander::plugin::types,
            "rcommander:plugin/host": crate::bindings::rcommander::plugin::host,
            "rcommander:plugin/source": crate::bindings::rcommander::plugin::source,
            "rcommander:plugin/settings": crate::bindings::rcommander::plugin::settings,
        },
    });
}

/// The file-system world's own interfaces: `ask` and the `filesystem` export (RC-120-41), which a
/// connection (RC-130-09) has too.
pub(crate) mod filesystem_world {
    wasmtime::component::bindgen!({
        path: "../rc-plugin-api/wit",
        world: "filesystem-plugin",
        imports: { default: async },
        exports: { default: async },
        with: {
            "rcommander:plugin/types": crate::bindings::rcommander::plugin::types,
            "rcommander:plugin/host": crate::bindings::rcommander::plugin::host,
            "rcommander:plugin/source": crate::bindings::rcommander::plugin::source,
            "rcommander:plugin/sink": crate::bindings::rcommander::plugin::sink,
            "rcommander:plugin/settings": crate::bindings::rcommander::plugin::settings,
        },
    });
}
