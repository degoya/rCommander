# {{PLUGIN_NAME}}

A content plugin for rCommander: values read from a file, shown as columns of a panel and sorted
by. A person adds a column of the plugin in the column set editor; rCommander then asks the
plugin about each file its manifest claims.

## What is here

- `manifest.toml` - who the plugin is, which files it reads (`[match]`) and the name its fields go
  by (`[content] prefix`)
- `src/lib.rs` - the logic, plain Rust: the fields, and their values from one text file
- `src/types.rs` - the contract's shapes the logic uses
- `src/guest.rs` - the translation into the contract, built for `wasm32` only
- `src/lib_tests.rs` - tests on files in memory
- `locales/en.json` - the plugin's name, description, column titles and failure texts
- `wit/rcommander.wit` - the contract, a copy of the one rCommander speaks

The example reads text files: `lines` (a number), `line_ending` (one of four choices) and
`first_line` (a text). Replace them with your format's own.

## Four rules worth knowing first

- `fields` is a fixed list. rCommander asks for it once per installed version and addresses a
  field by its key, so keep a key once people use it; `lines` in a column set stays `lines`. Keys
  of fields, units and choices are 1 to 32 characters of `a-z`, `0-9` and `_`. Their texts are
  the codes `<id>.field.<key>`, `<id>.unit.<key>` and `<id>.choice.<key>` of `locales/en.json`;
  without one the key is shown as it is.
- `get` answers one value per (field, unit) pair it was asked for, in the same order; a list of
  another length is refused as a whole. All pairs of a call are about one file, so read it once.
- What takes long is answered `delayed` while `slow-allowed` is false: rCommander shows the rest
  and asks again in the background. Once slow is allowed, `delayed` is an error.
- rCommander checks each value: of its field's type, a float finite, a date from 1601 to 9999, a
  time in UTC, a choice the field has, a text cut at 1024 characters. A file without the value is
  `empty`, not a failure.

The file is the only thing the plugin reaches: no network, no other file, nothing written.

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
run asks for every field of an empty file: each has to end in a value, in none or in a refusal,
not in a crash. `plugin-signing.key` is yours alone: keep it out of version control.

Licence: MIT.
