# {{PLUGIN_NAME}}

A connection for rCommander: a server of your own as a drive. The person enters an address, a share
and a token in the connection manager; the panel then lists, opens, copies and deletes the server's
files as it does an SFTP server's.

## What is here

- `manifest.toml` - who the plugin is, its scheme and form, and what it may reach:
  `net_http = { entered = true }` and the token slot `secrets = ["api_token"]`
- `src/lib.rs` - the logic, plain Rust: `list`, `stat`, `read`, `write`, `mkdir` and the two
  `remove`s over plain HTTP requests
- `src/types.rs` - the contract's shapes the logic uses
- `src/guest.rs` - the translation into the contract, built for `wasm32` only
- `src/lib_tests.rs` - tests against a server that answers from a table
- `locales/en.json` - the plugin's name, description, failure codes and the form's labels
- `wit/rcommander.wit` - the contract, a copy of the one rCommander speaks

The example asks `GET /files/<folder>/` for a listing, one entry per line, and `GET /files/<file>`
for a file; `PUT` and `DELETE` of the same addresses write and remove. Replace them with your
server's own API. An address is relative: rCommander resolves it against the one the person entered
and refuses any other scheme, host or port.

## Four rules worth knowing first

- The token is never yours. Write `{{secret:api_token}}` into a header value and rCommander puts the
  stored token there on the way out, to the entered address only. A marker in the address or the body
  is refused; what a server echoes back is masked.
- A file's bytes go through `http-streams`, straight between the server and rCommander, never
  through the plugin's memory: `receive` for reading, `send` for writing. `http.request` is for
  small answers; its body is held in memory and masked.
- Encode every name in an address yourself: a bare `%` is refused, and `.` and `..` are refused in
  any spelling.
- Everything you answer is checked: a name with a `/` or a control character is left out, more than
  4096 entries in one answer are refused - use the cursor.

## Versions

`stat-version` answers which version of a file is there, here its `ETag`. rCommander then names it in
every `read-version`, `write-version` and `remove-version`, which send it as `If-Match`: a file
replaced by one of the same size within the same second is told apart, and never read, replaced or
removed for the other. Such a call does nothing while another version is there and answers `io` with
the code `version.changed`. The server has to compare and act in one step, since a look beforehand
misses what comes after it. One that has no `ETag`, only weak ones (`W/`), or does not know
`If-Match`: answer none, and rCommander goes by size and time. `rename-version` belongs to the
feature `rename`.

## Writing

This plugin sends a file of up to 64 MiB in one request, makes folders and deletes. `features` in
`manifest.toml` names what your server can do, and `src/guest.rs` has the calls:

| Feature | The call |
| --- | --- |
| `write` | `write`; every other feature but `free_space` needs it |
| `whole_writes` | none: a file you write appears complete or not at all |
| `append` | `write` with the mode `append`, so an upload can go on where it stopped |
| `rename`, `rename_folders` | `rename` |
| `mkdir`, `delete` | `mkdir`; `remove-file` and `remove-dir` |
| `set_mtime`, `set_attributes`, `free_space` | the calls of the same name |

A larger file goes in parts, each one `http-streams.send` with an offset and a length of its own, when
the server can put them together: `plugins/s3-storage` in rCommander's sources does so, and renames.
`plugins/memory-drive` there has `append`, `set_mtime`, `set_attributes` and `free_space`, without a
server.

An upload has to end when `source.should-stop` answers true. Take back first what you began on the
server, with `http.request`: it still goes out then.

## Signed requests

A server that wants requests signed the AWS way needs no code for it. The manifest names the slots,
rCommander signs every request on its way out, and the plugin sees neither the key nor the signature:

```toml
[connection]
fields = [{ key = "region", required = true, default = "us-east-1" }]

[capabilities]
net_http = { entered = true }
secrets = ["access_key", "secret_key"]
sign = { scheme = "aws-sigv4", service = "s3", region = "region", key_id = "access_key", secret = "secret_key" }
```

`region` is a field of the form, `key_id` and `secret` are slots, and so is `token`, which may be
left out. The plugin then sends no `Authorization` header and no marker of these slots; both are
refused. `plugins/s3-storage` is built that way.

## Questions

`ask` puts a question to the person while a call runs, in rCommander's dialog: `confirm` (yes or no),
`choice` (one of at most 16) and `text`. The texts are codes of `locales/en.json`, at most eight
questions a call. Nobody answers in the background or for an MCP client: `confirm` is false then and
the others are none, and the call has to end well. Never ask for a password: a secret is a slot. The
scaffold `filesystem` asks with `confirm`, and its README has the other two.

## What else the contract offers

`sink.committed` is the number of bytes a `read` handed over, for a server whose lengths you do not trust.

**Settings of its own**: up to 16 `[[settings]]` in `manifest.toml` - a `choice` with its `values`, or
a `text`, `masked = true` for an access token - appear on the plugin's page in Settings -> Plugins, and
`settings::setting("<key>")` in `src/guest.rs` reads one. A plugin may import `settings` only when
its manifest declares one. The scaffolds `viewer` and `compare` have a setting to copy.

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

`cargo test` runs the tests on your own machine, without a WebAssembly toolchain.
`plugin-signing.key` is yours alone: keep it out of version control.

Licence: MIT.
