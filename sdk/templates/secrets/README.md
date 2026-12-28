# {{PLUGIN_NAME}}

A secret source for rCommander: a password manager as the source of a connection's password,
private key or passphrase. rCommander asks it while it connects and keeps the answer in memory
only; the plugin never receives a secret of rCommander's.

## What is here

- `manifest.toml` - who the plugin is and what it may reach: `net_http = { loopback = 8087 }`
- `src/lib.rs` - the logic, plain Rust: `status`, `search` and `get` against a local bridge, and
  `checkout` and `checkin` for a system that lends
- `src/types.rs` - the contract's shapes the logic uses
- `src/guest.rs` - the translation into the contract, built for `wasm32` only
- `src/lib_tests.rs` - tests against a bridge that answers from a table
- `locales/en.json` - the plugin's name, description and failure codes
- `wit/rcommander.wit` - the contract, a copy of the one rCommander speaks

The example speaks to a bridge on `localhost:8087` with plain-text requests (`/status`,
`/search?q=`, `/secret/<id>/<field>`). Replace them with your manager's own local API and
change the port in `manifest.toml` to the one it listens on. A secret
source reaches that one port of this machine over plain HTTP and nothing else: the install
preview shows it, and installing is the person's confirmation.

## Three rules worth knowing first

- `search` answers ids, titles, users and addresses - never a value. Drop whatever else your
  manager's search answers before you hand entries back.
- Unlocking is the manager's own business. Answer `locked` from `status` and let the person
  unlock in the manager; never ask for a master password.
- A failure code is yours only under your plugin's id (`<id>.<condition>`) and translated in
  `locales/en.json`; the host drops any other but `checkout.reason_required` ("Lending").

## Lending

A system for privileged access lends a secret for one session and takes it back. Take the `#` off
`[secrets] checkout = true` in `manifest.toml`, and rCommander asks `checkout-for` in place of `get`
when it connects, and `checkin` when the last session with the secret has ended. `src/lib.rs` has
both, and tests of them:

- `target` is the server the secret is for: its host, port and user, and its IP address when
  rCommander knows it.
- `reason` is what the person wrote. A system that wants one and got none answers the code
  `checkout.reason_required`: rCommander then asks the person, and the next connect has it.
- The answer names the lease, its end if it has one, and the account when it is another than the
  connection's: a plain login name, or `name@domain` or `DOMAIN\name`.
- `checkin` is asked again later when it fails, so a lease the system no longer knows is a success.
- `checkout`, without a server, is there for contracts before 0.9.0; rCommander asks a plugin of
  this one `checkout-for` only.
- While a secret is on its way rCommander keeps none of the plugin's log lines, and shows an
  ellipsis for every placeholder of a failure's text: write it so that it reads without.

## What else the contract offers

**A server in the network** in place of a program on this machine: `net_http = { entered = true }`
and `secrets = ["api_token"]` in `[capabilities]`. The person enters the address and the token, the
plugin sends a marker in place of the token and asks relative addresses (`/api/...`). The scaffold
`inventory` is built that way: `rcommander plugin new --type inventory`.

**Settings of its own**: up to 16 `[[settings]]` in `manifest.toml` - a `choice` with its `values`, or
a `text`, `masked = true` for an access token - appear on the plugin's page in Settings -> Plugins, and
`settings::setting("<key>")` in `src/guest.rs` reads one. A plugin may import `settings` only when
its manifest declares one. The scaffolds `viewer` and `compare` have a setting to copy.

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
conformance run asks the source while its port is refused, as when the manager is not running:
`status` and `search` have to answer or refuse, not crash. `plugin-signing.key` is yours alone:
keep it out of version control.

Licence: MIT.
