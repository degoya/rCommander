# {{PLUGIN_NAME}}

A file system plugin for rCommander: a tree of files of the plugin's own, opened from the drive bar
and used in a panel like any other. Enter goes in, F3 and F5 read, search and compare work on it,
and - when the manifest says so - copies go into it.

## What is here

- `manifest.toml` - who the plugin is, what its paths start with (`[filesystem] scheme`) and what
  it does beyond listing and reading (`features`)
- `src/lib.rs` - the logic, plain Rust: a tree held in memory
- `src/types.rs` - the contract's shapes the logic uses
- `src/guest.rs` - the translation into the contract, built for `wasm32` only
- `src/lib_tests.rs` - tests on a tree in memory
- `locales/en.json` - the plugin's name, description and the text of its failure codes
- `wit/rcommander.wit` - the contract, a copy of the one rCommander speaks

The example keeps up to 4 MiB in memory and forgets it when the tree is closed. Replace it with
your own.

## Six rules worth knowing first

- Paths are the tree's own: absolute, `/`-separated, `/` the root. The plugin never sees a path of
  the person's machine; bytes come from a `source` and go into a `sink` rCommander opened.
- `list` answers a batch of at most 4096 entries and a cursor of at most 1 KiB for the next one;
  no cursor ends the folder. The same cursor twice in a row ends the listing with an error.
- Every name is checked by rCommander: one with `/`, `\` or a control character, `.`, `..` and one
  listed twice is not shown. A size of 2^63 or more and a time outside the years 1601 to 9999
  count as unknown.
- `read` writes from the sink's byte 0 on, front to back, at most 1 MiB at once and never more than
  it was asked for; anything else fails the read.
- A path that is not there answers `not-found`, a taken one in the mode `create-new` answers
  `exists`: rCommander decides by these two what a copy does next.
- One store is one tree. With `[limits] max_concurrent` above 1 rCommander opens several, and they
  share no memory - only a tree whose contents lie elsewhere may ask for it.

`read` and `write` may run as long as bytes move; every other call has 15 seconds. The interface
`ask` puts a question to the person while a call runs (`confirm`, `choice`, `text`): its texts are
codes of `locales/en.json`, at most eight questions a call, and the time the person takes is not
yours. Expect no answer - a copy in the background and an MCP client have nobody to ask - and never
ask for a password.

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

`cargo test` runs the tests on your own machine, without a WebAssembly toolchain. The conformance
run lists the root to its end, asks for a path that is not there, which has to answer `not-found`,
and for paths with `..` in them, where nothing may be found. `plugin-signing.key` is yours alone:
keep it out of version control.

Licence: MIT.
