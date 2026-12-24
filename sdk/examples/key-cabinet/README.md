# Key cabinet: an example of a secret source

A complete plugin of the kind `secrets` to read, run and take apart. rCommander borrows a
connection's password, private key or passphrase from an invented key cabinet when it connects, and
gives it back when the session ends.

The cabinet, its keys and its protocol are made up for this example. `examples/cabinet_server.rs` is a toy
to run beside the plugin: it checks nobody, encrypts nothing and is no model for a real server.

## Try it

From the root of rCommander's repository, with the toy cabinet running in one terminal:

```bash
cargo run -p rc-example-key-cabinet --example cabinet_server
```

and the plugin built, packaged and checked in another:

```bash
scripts/check-sdk-scaffold.sh key-cabinet
```

This leaves `target/sdk-examples/key-cabinet.rcplug`, signed with a key made for this one run. Then,
in rCommander:

1. Settings, Plugins, Install: choose the package. The preview names the one port the plugin may
   reach and the fingerprint of the key.
2. In a connection's dialog, under Secret source, choose "Key cabinet (example)", search for
   `harbour` and take the entry for the password.
3. Connect. rCommander says that the source wants a reason: type one under Secret source, choose
   Set and connect again. The cabinet prints the loan, and once the session ends or the login fails,
   the return of the key.

Start the cabinet with `-- --locked` to see what a locked source looks like.

## Read it

Read the files in this order:

1. `manifest.toml` - what the plugin is, the one port it may reach, that it lends
   (`[secrets] checkout = true`) and its one setting.
2. `src/types.rs` - the contract's shapes as plain Rust. `Http` is a trait, so the logic runs
   against anything that answers a request. `Grant` writes its own `Debug`, without the value.
3. `src/lib.rs` - the logic, a function per question of the contract:
   - `status` never fails. A cabinet that does not answer is `unreachable`, one that waits for its
     owner is `locked`; the plugin never asks for a master password.
   - `search` takes the four columns it knows from each line and stops at `limit`: a longer answer
     is refused as a whole. There is no value in it.
   - `get` answers one field for good. A source that lends is not asked it for a connection.
   - `checkout_for` hands on the person's reason and the server the key is for, and answers the
     value, the account it belongs to and when the loan ends.
   - `checkin` gives it back. rCommander tries a failed one again, up to once an hour, so a failure
     has to mean "still lent": a cabinet that is locked or does not answer. A loan the cabinet no
     longer knows is a success, for then nothing is left to give back.
4. `src/guest.rs` - the translation into the contract, compiled for `wasm32` only. No decision is
   made in it, which is why it has no test.
5. `src/lib_tests.rs` - the logic against the real toy server, over a real socket on a free port.

## Two kinds of failure codes

- `checkout.reason_required` is the contract's: rCommander knows it, has its text and asks the
  person for a reason.
- `<plugin id>.locked` and `<plugin id>.no_answer` are the plugin's own. Their texts are in
  `locales/`, in English and in every other language the plugin speaks. A code without a text is
  shown as a plain failure.

Write such a text so that it reads without parameters: of a call that hands out a secret rCommander
keeps neither parameters nor log lines, because either could carry the secret.

## Make it yours

Do not copy this folder; it is a member of rCommander's workspace. `rcommander plugin new --type
secrets --out <folder>` writes a crate of your own, with its own id, key and copy of the contract.
Then take from here what you need. The scaffold can lend too; this example shows it whole, with a
server on the other side.

Licence: MIT.
