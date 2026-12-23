# {{PLUGIN_NAME}}

A compare plugin for rCommander: two files compared by what they hold rather than line by line.
When a person compares two files by content and both have an extension the manifest claims,
rCommander hands them to the plugin and offers its answer as the Structure view of the compare
window, beside the line diff: every change with its path, its kind (added, removed, changed,
moved), the old and the new value, and the lines a click jumps to.

## What is here

- `manifest.toml` - who the plugin is and which files it compares (`[match] extensions`)
- `src/lib.rs` - the logic, plain Rust: two `key=value` files compared by key
- `src/types.rs` - the contract's shapes the logic uses
- `src/guest.rs` - the translation into the contract, built for `wasm32` only: it reads both
  files through `source` and answers `status` and `compare`
- `src/lib_tests.rs` - tests on two strings
- `locales/en.json` - the plugin's name, description and the text of its notice codes
- `wit/rcommander.wit` - the contract, a copy of the one rCommander speaks

The example compares Java properties files: a reordered line is no change, a key found twice is a
notice, and the setting `ignore_case` takes `True` and `true` for the same. Replace it with your format's own reading.

## Three rules worth knowing first

- The two files are the only thing the plugin reaches: no network, no other file, nothing written.
  Key and credential files are never handed to a plugin, and neither is a file larger than the
  person's limit (`plugins.compare_limit_mib`).
- rCommander checks the answer: at most 10 000 changes - list the first ones and set `truncated`
  when there are more; a longer list is refused as a whole -, every value cut at 1024 characters,
  the counts of the summary never below the changes listed, a notice code only from the plugin's
  own namespace (its id).
- `status` says whether the plugin compares now. A paid plugin without a valid licence answers
  `unlicensed`, and rCommander shows the line diff alone.

## What else the contract offers

**The rest of a change**: `moved` is a kind for formats where the place of a value counts, `column`
the column of a table (this example has neither), and a notice's `params` fill the `{placeholder}`s
of its text.

**Settings of its own**: up to 16 `[[settings]]` in `manifest.toml` - a `choice` with its `values`, or
a `text`, `masked = true` for a licence key - appear on the plugin's page in Settings -> Plugins, and
`settings::setting("<key>")` in `src/guest.rs` reads one. A plugin may import `settings` only when
its manifest declares one. `ignore_case` is one.

**Progress** needs no code: rCommander counts the bytes that pass through its sources and sinks, so
the contract's `progress` need not be called. Ask `should-stop` between two windows all the same.

**`host`** is there for every plugin: `log(level, text)` writes a line into rCommander's log,
`now_unix_seconds()` is the time and `random_bytes(count)` is chance.

**Another language** is a copy of `locales/en.json` under its two letters, `locales/de.json`, with
the same codes, the texts translated and every `{placeholder}` kept; `plugin package --locales
locales` takes every file of the folder. A text missing there is shown in English, which has to be
there. rCommander's sources have plugins with four languages in `plugins/`.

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
conformance run compares two identical empty files: `compare` has to find no change, or refuse,
not crash. `plugin-signing.key` is yours alone: keep it out of version control.

Licence: MIT.
