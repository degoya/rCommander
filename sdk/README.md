# Writing an rCommander plugin

Copied and adapted from rDownloader's `sdk/README.md` at commit 26c8592a6.

A plugin is a signed WebAssembly component. It runs in a sandbox with no file system, no
processes, no network and no WASI, and reaches exactly the interfaces its kind is made of and its
manifest grants - nothing is granted implicitly and nothing can be requested at run time. The
handbook is the wiki's page *Plugin development*
(<https://github.com/degoya/rCommander/wiki/plugin-development>), whose last part, *The
contract*, is generated from the WIT by `scripts/wit-reference.sh`.

Each kind of the contract has a scaffold, one per `--type`, and a complete plugin to read beside it:

| Type | What it is for | The scaffold (`templates/<type>/`) | A complete plugin to read |
| --- | --- | --- | --- |
| `viewer` | Shows a file in the Lister (F3) and Quick View as text, coloured text, Markdown, a picture, a tree or pages | CSV and TSV as a Markdown table, any other file as text | [`plugins/json-viewer`](../plugins/json-viewer) and the other viewers in `plugins/` |
| `secrets` | A source outside rCommander for a connection's password, key or passphrase, read or lent for a session | plain-text requests to a local bridge on one loopback port; lending and giving back beside them | [`examples/key-cabinet`](examples/key-cabinet): keys lent with a reason and an end by an invented key cabinet |
| `inventory` | The hosts of a server inventory, kept as a folder of connections | one plain-text request to the address the person entered, the API token sent as a `{{secret:api_token}}` marker the host fills in | [`examples/machine-list`](examples/machine-list): an invented machine list over HTTP, page by page |
| `compare` | Two files compared by what they hold as the compare window's Structure view, beside the line diff | two `key=value` files compared by key; a key found twice is a notice, a setting ignores upper and lower case | [`examples/subtitle-compare`](examples/subtitle-compare): two `.srt` subtitle files, cue by cue |
| `packer` | An archive format rCommander has not built in, opened in a panel like a folder and, by its manifest's `features`, packed into | Unix `ar` archives with short member names: list, extract, pack, add, delete | [`plugins/cpio-packer`](../plugins/cpio-packer) |
| `content` | Values read from a file, shown as columns of a panel and sorted by | the lines, length (characters or words), line ending and first line of a text file; a large file's lines are counted in the background | [`plugins/image-info`](../plugins/image-info) |
| `filesystem` | A tree of files of the plugin's own, opened from the drive bar and used in a panel like any other; written to by its manifest's `features` | a small tree in memory: list, read, write and continue, create folders, rename, delete, a question to the person | [`plugins/memory-drive`](../plugins/memory-drive) |
| `connection` | A server of your own as a drive | a file listing over HTTP: read, write, create folders, delete; the token sent as a `{{secret:api_token}}` marker | [`plugins/s3-storage`](../plugins/s3-storage) |

The command kind follows with its stage, its scaffold and its example.

Start from a scaffold, and read an example when you want to know how the rest is done. The plugins
in `examples/` are written to be read: each has a README that walks through its code and says how
to try it, and the two that need a server bring a small one with invented data
(`cargo run -p rc-example-key-cabinet --example cabinet_server`, `cargo run -p
rc-example-machine-list --example list_server`). They are members of rCommander's workspace and part of none of its
packages; `scripts/check-sdk-scaffold.sh <name>` builds, packs and checks one. The plugins in
`plugins/` are the ones rCommander itself ships, but for `memory-drive`, which is an example too.

A scaffold is a small, working plugin of its kind rather than a set of signatures, with the
promises the host makes to that kind written at the top of `src/lib.rs`. They shape the code, so
they are worth reading before changing it. Everything that can run without a WebAssembly
toolchain lives outside the component, and `src/guest.rs` - the translation into the WIT
vocabulary - exists only on `wasm32`, so `cargo test` runs a fresh scaffold's tests straight
away. Each carries a `CHANGES.md` for its release notes, a `## <version>` section per version in
one to three sentences for the people who install it, and a `README.md`.
`scripts/check-sdk-templates.sh` fails when a world of the contract has no scaffold, a scaffold
lacks its `README.md`, `CHANGES.md` or a test, its `wit/` differs from the contract, or its
`wit-bindgen`, `api_version`, `min_app_version` or the release `ci/plugin.yml` pins disagree. It
fails as well when a world has no complete plugin to read, or an example lacks its `README.md`,
`CHANGES.md`, a test or the MIT licence.

## Start

```bash
rcommander plugin new --type viewer --out ./my_viewer
cd my_viewer
cargo test
cargo build --release --target wasm32-unknown-unknown
wasm-tools component new target/wasm32-unknown-unknown/release/my_viewer.wasm \
  -o target/my_viewer.wasm
```

`plugin new` carries the scaffolds inside `rcommander.exe`, so it needs no checkout of
rCommander. The directory name becomes the crate name and the key's name; `--name` sets a
different one. The scaffold needs the `wasm32-unknown-unknown` target (`rustup target add
wasm32-unknown-unknown`) and `wasm-tools` 1.264.0 - the version rCommander's own plugins are made
with, `cargo install wasm-tools --version 1.264.0 --locked`. `cargo build` makes a core module
that carries the world `src/guest.rs` generates; `wasm-tools component new` turns it into the
component, with no WASI adapter, because a plugin imports nothing but the contract.

The scaffold compiles, packages and passes conformance before you change a line of it - so the
first failure you see is about your code and not about the setup. It brings its own copy of the
contract in `wit/`, its own id (a UUIDv7) and its own Ed25519 key pair in `plugin-signing.key`,
which belongs in your secret store and not in version control. `plugin new` writes a
`.gitignore` before the key, listing `plugin-signing.key`, `target/` and `*.rcplug`, so a first
`git add .` leaves the key out; keep those lines when you edit the file.

```bash
rcommander plugin package --manifest manifest.toml \
  --component target/my_viewer.wasm \
  --locales locales --key plugin-signing.key --output my_viewer.rcplug
rcommander plugin conformance my_viewer.rcplug \
  --trusted-key my_viewer-release-v1=<the public_key of manifest.toml>
```

`--key` may be left out when `RCOMMANDER_PLUGIN_SIGNING_KEY` holds the PEM text, which is how the
CI workflow below signs. `--development` writes an unsigned package instead; only development
mode (Settings -> Plugins, `plugins.development_mode`, and `--development-mode` of `verify` and
`conformance`) accepts one, so it is for a local test and never for a release.
`rcommander plugin keygen --out <file>` makes another key pair, for a release key kept apart
from the one `plugin new` wrote.

On Windows `rcommander.exe` is a program with a window: started from a console it writes into
that console, but the prompt may come back before it is done. `start /wait rcommander plugin
...` in cmd or `Start-Process -Wait` in PowerShell wait for it and its exit code.

## Translations

The scaffold ships `locales/en.json`, and English is the one language a localised plugin must
carry: a package with any locale file and no `en.json` is refused. Every code in it starts with
the plugin's id (`<id>.<condition>`): a plugin can neither override rCommander's own texts nor
another plugin's, and a failure code outside that namespace is dropped by the host - but for the
contract's own `checkout.reason_required` of a secret source.

To add a language, copy `locales/en.json` to its two lower-case letters, `locales/de.json`,
translate the texts and keep every code and every `{placeholder}`. `plugin package --locales
locales` takes each file of the folder, at most 16; a text a language lacks is shown in English.
The plugins in `examples/` ship four languages.

## What conformance checks

`plugin conformance` answers one question: would this rCommander run your package? It verifies
the archive, the manifest, the API version, the locales, the signature, the limits and every
import exactly as installation does (`package`), instantiates the component against the world
its kind declares (`world`), and asks it one question of its kind without a network:

| Check | Kind | The question |
| --- | --- | --- |
| `viewer_empty_source` | viewer | `probe`, `open` and the first output the document names, on an empty file named like one `[match]` claims, end in an answer or a refusal - never a trap, an exhausted budget or an answer against the rules |
| `compare_identical` | compare | `status`, then `compare` of two identical empty files named like one `[match]` claims, ends in an answer without a change or a refusal - never a trap, an exhausted budget or an answer against the rules |
| `content_empty_source` | content | `fields`, then `get` of every field and unit of an empty file named like one `[match]` claims, without and with slow values allowed, end in values the host accepts, in none or in a refusal - never a trap, an exhausted budget or an answer against the rules |
| `filesystem_tree` | filesystem | `/` is a folder and lists to its end, a path that is not there answers `not-found` to `stat` and `list`, and `stat` finds nothing at paths with `..` in them - never a trap, an exhausted budget or an answer against the rules |
| `connection_offline` | connection | without a server - every request denied - `stat` and `list` end in an answer or a refusal, and `stat` finds nothing at paths with `..` in them - never a trap, an exhausted budget or an answer against the rules |
| `secrets_no_service` | secrets | without its service - every request denied - `status`, then `search`, end in an answer or a refusal - never a trap, an exhausted budget or an answer against the rules |
| `inventory_no_service` | inventory | without its system - every request denied - `list` ends in an answer or a refusal - never a trap, an exhausted budget or an answer against the rules |
| `packer_empty_archive` | packer | `open` of an empty file named like one `[match]` claims, then `list` to its end, end in answers the host accepts or a refusal - never a trap, an exhausted budget or an answer against the rules |

It does **not** check that your viewer shows a real file correctly. A package that passes every
check can still be wrong about its format; the report says what was verified, not that the plugin
is good. `--json` prints a report with one entry per check, and the command exits non-zero if
anything failed, so a CI job can gate on it without parsing output.

## Capabilities

Each grant in `[capabilities]` is one WIT interface. A component that imports an interface its
manifest does not grant is refused when it is packaged, again when it is installed, and it cannot
be instantiated at all - so asking for less than you use fails at build time rather than on a
person's file. What a kind may ask for:

| Kind | Grants |
| --- | --- |
| `viewer`, `compare`, `content`, `packer`, `filesystem` | none: they reach what a call hands them and nothing else |
| `secrets` | `net_http = { loopback = <port> }`, one port of this machine, or `net_http = { entered = true }` with `secrets = ["<slot>"]`, the server the person entered |
| `inventory`, `connection` | `net_http = { entered = true }`, the one address the person entered, and `secrets = ["<slot>"]` |
| `connection` | also `sign`, every request signed by rCommander |

A `secrets` slot is a value the person stores for the source or connection. The plugin names it as
`{{secret:<slot>}}` in a header and never sees it. Every plugin has `host` (log, time, random
bytes) without asking, and `settings` when its manifest declares one. The install preview shows the
grants, and an update that asks for more says so.

A component that imports anything outside `rcommander:plugin` - above all a `wasi:` interface
pulled in by a dependency - is refused the same way. `scripts/check-plugin-imports.sh` in
rCommander's repository reads the import section with `wasm-tools` and names the interface; the
CI workflow below runs the same check.

## CI

`ci/plugin.yml` is a GitHub Actions workflow that tests, builds, rejects imports outside the
contract, packages, verifies and runs conformance. Copy it into `.github/workflows/`, set
`PLUGIN_SIGNING_KEY` as a repository secret holding the PEM text of `plugin-signing.key`, and put
your crate name into `COMPONENT`. It runs on a Windows runner with the rCommander release named in
`RCOMMANDER_VERSION`, checked against the release's `SHA256SUMS` before it runs. The pin is the
release this SDK came with, which accepts the scaffolds' `api_version`; bump it when you build
against a newer contract.

The workflow reads the repository and nothing more (`permissions: contents: read`), and its
actions are pinned to commits. Only a push to the default branch or a tag signs: the signing key
reaches that one step and no other, while a pull request builds an unsigned development package
and runs the same verification and conformance in development mode.

## The contract

`wit/rcommander.wit` in your scaffold is the contract. `api_version` in your manifest names the
WIT package version you built against (`rcommander:plugin@0.10.0`), and an rCommander that does
not support it refuses your package rather than running it against a contract you did not write
for. A template's `min_app_version` is the release the SDK came with, the first that accepts its
`wit/` copy. There is no compatibility promise before the contract's 1.0; an rCommander still
runs a package built against any contract from 0.1.0 on.

A plugin reads its own `[[settings]]` through the `settings` interface (since 0.2.0); it may
import `settings` only when its manifest declares at least one setting. A plugin that never calls
it does not import it.

## Licence

The SDK - the scaffolds, the examples and the CI workflow - is MIT licensed, unlike rCommander itself
(GPL-3.0-or-later), so a plugin built from it may carry any licence.
