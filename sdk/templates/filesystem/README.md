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

The example keeps up to 4 MiB in memory, 8 MiB once the person allowed it, and forgets it when the
tree is closed. Replace it with your own.

## Seven rules worth knowing first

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
- `stat-version` answers a token that is another one once a file's contents are: here a count of the
  writes. rCommander then reads, replaces and removes a file as that version, so one of the same size
  and time in its place is told apart. The four `...-version` calls do nothing while another version is
  there and answer `io` with the code `version.changed`. A tree that cannot tell answers none, and
  the four are never called.
- One store is one tree. With `[limits] max_concurrent` above 1 rCommander opens several, and they
  share no memory - only a tree whose contents lie elsewhere may ask for it.

`read` and `write` may run as long as bytes move; every other call has 15 seconds. The interface
`ask` puts a question to the person while a call runs (`confirm`, `choice`, `text`): its texts are
codes of `locales/en.json`, at most eight questions a call, and the time the person takes is not
yours. Expect no answer - a copy in the background and an MCP client have nobody to ask - and never
ask for a password. The example asks with `confirm` whether the tree may grow. The other two, where
`prompt` makes an `ask::Prompt` as `confirm` in `src/guest.rs` does:

```rust
// The place of the chosen option, at most 16 of them; `None` without an answer.
let chosen = ask::choice(&prompt("<id>.which"), &[prompt("<id>.first"), prompt("<id>.second")]);
// The text typed, the second value being what stands in the field.
let name = ask::text(&prompt("<id>.name"), Some("untitled"));
```

## What else the contract offers

**The other features**, each named in `manifest.toml` and filled in in `src/guest.rs`:

| Feature | What it takes | A plugin that has it |
| --- | --- | --- |
| `set_attributes` | the function of that name, and `attributes` in every entry: read-only 1, hidden 2, system 4, archive 32 | `plugins/memory-drive` |
| `whole_writes` | no function; in place of `append`, for a tree that shows a file only when it is complete | `plugins/s3-storage` |

Without `rename` and `append` a copy that was cut off starts again. Both plugins are in rCommander's
sources. A tree on a server is a plugin of the kind `connection`; this kind has no network.

**Settings of its own**: up to 16 `[[settings]]` in `manifest.toml` - a `choice` with its `values`, or
a `text`, `masked = true` for an access token - appear on the plugin's page in Settings -> Plugins, and
`settings::setting("<key>")` in `src/guest.rs` reads one. A plugin may import `settings` only when
its manifest declares one. The scaffolds `viewer` and `compare` have a setting to copy.

**Progress** needs no code: rCommander counts the bytes that pass through its sources and sinks, so
the contract's `progress` need not be called. Ask `should-stop` between two windows all the same.

**`host`** is there for every plugin: `log(level, text)` writes a line into rCommander's log,
`now_unix_seconds()` is the time and `random_bytes(count)` is chance, which starts this tree's versions.
This tree leaves a new file's
time unknown until rCommander sets it; `plugins/memory-drive` puts the clock's there.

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

`cargo test` runs the tests on your own machine, without a WebAssembly toolchain. The conformance
run lists the root to its end, asks for a path that is not there, which has to answer `not-found`,
and for paths with `..` in them, where nothing may be found. `plugin-signing.key` is yours alone:
keep it out of version control.

Licence: MIT.
