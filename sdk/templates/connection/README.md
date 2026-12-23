# {{PLUGIN_NAME}}

A connection for rCommander: a server of your own as a drive. The person enters an address, a share
and a token in the connection manager; the panel then lists, opens and copies the server's files as
it does an SFTP server's.

## What is here

- `manifest.toml` - who the plugin is, its scheme and form, and what it may reach:
  `net_http = { entered = true }` and the token slot `secrets = ["api_token"]`
- `src/lib.rs` - the logic, plain Rust: `list`, `stat` and `read` over two plain HTTP requests
- `src/types.rs` - the contract's shapes the logic uses
- `src/guest.rs` - the translation into the contract, built for `wasm32` only
- `src/lib_tests.rs` - tests against a server that answers from a table
- `locales/en.json` - the plugin's name, description, failure codes and the form's labels
- `wit/rcommander.wit` - the contract, a copy of the one rCommander speaks

The example asks `GET /files/<folder>/` for a listing, one entry per line, and `GET /files/<file>`
for a file. Replace both with your server's own API. An address is relative: rCommander resolves it
against the one the person entered and refuses any other scheme, host or port.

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

## Writing

This plugin only reads. For more, name what your server can do in `features` and fill in the call in
`src/guest.rs`:

| Feature | The call |
| --- | --- |
| `write` | `write`; every other feature but `free_space` needs it |
| `whole_writes` | none: a file you write appears complete or not at all |
| `append` | `write` with the mode `append`, so an upload can go on where it stopped |
| `rename`, `rename_folders` | `rename` |
| `mkdir`, `delete` | `mkdir`; `remove-file` and `remove-dir` |
| `set_mtime`, `set_attributes`, `free_space` | the calls of the same name |

An upload has to end when `source.should-stop` answers true. Take back first what you began on the
server, with `http.request`: it still goes out then.

A server that wants signed requests of the AWS kind needs no code for it: `sign` in `[capabilities]`
lets rCommander sign them, and the plugin never sees the key.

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
