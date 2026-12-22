//! A plugin's linear memory and its fuel are held to their limits by the engine itself, on the
//! smallest guest there is (RC-120-19, from rDownloader's RD-1610-03): written with the move to
//! Wasmtime 52 and there for the next engine too, beside the table cap in `runtime_tests.rs`.

use std::sync::{Arc, atomic::AtomicBool};

use super::{PluginLimits, PluginStoreState, SandboxEngine};

/// A WebAssembly page.
const PAGE: u64 = 64 * 1024;

/// A core module with one memory of one page and no maximum of its own, and `grow(n)`, which
/// runs `memory.grow 0 n` and returns the old size in pages (-1 on a refused grow).
const MEMORY_GROWER: &[u8] = &[
    0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00, // magic, version
    0x01, 0x06, 0x01, 0x60, 0x01, 0x7f, 0x01, 0x7f, // type: (i32) -> i32
    0x03, 0x02, 0x01, 0x00, // function 0 has type 0
    0x05, 0x03, 0x01, 0x00, 0x01, // memory 0: min 1 page, no max
    0x07, 0x08, 0x01, 0x04, b'g', b'r', b'o', b'w', 0x00, 0x00, // export "grow"
    0x0a, 0x08, 0x01, 0x06, 0x00, // code: one body, no locals
    0x20, 0x00, 0x40, 0x00, 0x0b, // local.get 0, memory.grow 0, end
];

/// `spin()`, a loop without an end.
const SPINNER: &[u8] = &[
    0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00, // magic, version
    0x01, 0x04, 0x01, 0x60, 0x00, 0x00, // type: () -> ()
    0x03, 0x02, 0x01, 0x00, // function 0 has type 0
    0x07, 0x08, 0x01, 0x04, b's', b'p', b'i', b'n', 0x00, 0x00, // export "spin"
    0x0a, 0x09, 0x01, 0x07, 0x00, // code: one body, no locals
    0x03, 0x40, 0x0c, 0x00, 0x0b, 0x0b, // loop, br 0, end, end
];

/// `module` on a fresh store with `limits`, a call begun.
async fn guest(
    limits: PluginLimits,
    module: &[u8],
) -> (wasmtime::Store<PluginStoreState>, wasmtime::Instance) {
    let sandbox = SandboxEngine::new(limits, 5_000).expect("sandbox");
    let module = wasmtime::Module::new(sandbox.engine(), module).expect("module");
    let mut store = sandbox
        .create_store("plugin", "1.0.0", Arc::new(AtomicBool::new(false)))
        .expect("store");
    sandbox.begin_call(&mut store, "test").expect("begin");
    let instance = wasmtime::Instance::new_async(&mut store, &module, &[])
        .await
        .expect("instance");
    (store, instance)
}

/// Up to the limit a grow succeeds; one page past it traps instead of taking host memory.
async fn grows_to(limits: PluginLimits) {
    let pages = i32::try_from(limits.memory_bytes / PAGE).expect("pages fit i32");
    let (mut store, instance) = guest(limits, MEMORY_GROWER).await;
    let grow = instance
        .get_typed_func::<i32, i32>(&mut store, "grow")
        .expect("grow export");
    let old = grow.call_async(&mut store, pages - 1).await;
    assert_eq!(old.expect("grow to the limit"), 1, "the old size");
    assert!(
        grow.call_async(&mut store, 1).await.is_err(),
        "growing past {pages} pages must trap"
    );
}

#[tokio::test]
async fn memory_cannot_grow_past_the_default_limit() {
    grows_to(PluginLimits::default()).await;
}

/// A smaller limit from the manifest is the one that holds, not the default.
#[tokio::test]
async fn memory_cannot_grow_past_a_manifests_smaller_limit() {
    grows_to(PluginLimits {
        memory_bytes: 4 * PAGE,
        ..PluginLimits::default()
    })
    .await;
}

/// A loop without an end stops at its fuel, long before the call's time is up.
#[tokio::test]
async fn an_endless_loop_ends_with_its_fuel() {
    let limits = PluginLimits {
        fuel: 10_000,
        ..PluginLimits::default()
    };
    let (mut store, instance) = guest(limits, SPINNER).await;
    let spin = instance
        .get_typed_func::<(), ()>(&mut store, "spin")
        .expect("spin export");
    let error = spin.call_async(&mut store, ()).await.expect_err("a trap");
    assert_eq!(
        error.downcast_ref::<wasmtime::Trap>(),
        Some(&wasmtime::Trap::OutOfFuel),
        "{error:?}"
    );
}
