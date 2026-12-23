# {{PLUGIN_NAME}}

A packer plugin for rCommander: an archive format rCommander has not built in. An archive the
manifest claims opens in a panel like a folder - Enter goes in, F3 and F5 work on what is inside,
search and compare by content read it - and, when the manifest says so, Alt+F5 packs into the
format.

## What is here

- `manifest.toml` - who the plugin is, which files it opens (`[match]`) and what it does beyond
  reading (`[packer] features`)
- `src/lib.rs` - the logic, plain Rust: Unix `ar` archives read and written
- `src/types.rs` - the contract's shapes the logic uses
- `src/guest.rs` - the translation into the contract, built for `wasm32` only: `open`, `list`,
  `extract`, `pack` and `delete`
- `src/lib_tests.rs` - tests on archives in memory
- `locales/en.json` - the plugin's name, description and the text of its failure codes
- `wit/rcommander.wit` - the contract, a copy of the one rCommander speaks

The example reads and writes `ar` archives with short member names. Replace it with your
format's own reading.

## Four rules worth knowing first

- The plugin sees handles, never paths: the archive file, the sink of each entry it was asked to
  extract (`entry-sinks`), the files it was asked to pack (`pack-sources`). No network, no other
  file.
- `list` answers at most 4096 entries a call and an empty list at the end; an entry's index is
  its position in the whole listing. rCommander checks every name as it checks a zip's: `..`,
  absolute paths, drive letters and reserved names never reach the disk, and a name with a
  control character refuses the listing.
- An entry is put in place only when its sink took exactly the size the listing stated and
  `finish` was called. Anything else - fewer bytes, more, a crash - discards it.
- A password is never asked by the plugin: when `open` answers `wrong-password`, rCommander asks
  the person and calls `open` again with what they typed.

A format that compresses names the feature `level` beside `pack`: the pack dialog then shows the
compression level and `pack` gets it in `options.level`. Without it no level is shown and the
value is always 6.

`extract`, `pack` and `delete` may run as long as bytes move; a call that moves none for the
plugin's time limit is ended. Testing an archive is `extract` into sinks that discard, so a
packer has no test of its own to write.

## Build, test, package

```bash
cargo test
cargo build --release --target wasm32-unknown-unknown
wasm-tools component new target/wasm32-unknown-unknown/release/{{PLUGIN_SLUG}}.wasm \
  -o target/{{PLUGIN_SLUG}}.wasm
rcommander plugin package --manifest manifest.toml \
  --component target/{{PLUGIN_SLUG}}.wasm \
  --locales locales --key plugin-signing.key --output {{PLUGIN_SLUG}}.rcplug
rcommander plugin conformance {{PLUGIN_SLUG}}.rcplug \
  --trusted-key {{PLUGIN_SLUG}}-release-v1=<the public_key of manifest.toml>
```

`cargo test` runs the tests on your own machine, without a WebAssembly toolchain. The
conformance run opens an empty file named like one the manifest claims: `open` has to answer or
refuse, not crash, and a listing has to end. `plugin-signing.key` is yours alone: keep it out of
version control.

Licence: MIT.
