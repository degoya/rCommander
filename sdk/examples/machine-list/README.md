# Machine list: an example of an inventory

A complete plugin of the kind `inventory` to read, run and take apart. It keeps a folder of
connections in step with the machines of an invented list: their addresses, ports, folders, tags
and notes.

The list, its machines and its protocol are made up for this example. `examples/list_server.rs` is a toy
to run beside the plugin: its token is printed in its source, it encrypts nothing and is no model
for a real server.

## Try it

From the root of rCommander's repository, with the toy list running in one terminal:

```bash
cargo run -p rc-example-machine-list --example list_server
```

and the plugin built, packaged and checked in another:

```bash
scripts/check-sdk-scaffold.sh machine-list
```

This leaves `target/sdk-examples/machine-list.rcplug`, signed with a key made for this one run.
Then, in rCommander:

1. Settings, Plugins, Install: choose the package. The preview names what it asks for: the address
   you will enter, and the secret `api_token`.
2. In Server inventories, add a new inventory with this plugin, the address
   `http://127.0.0.1:8742` and the token `invented-token`, both as the server prints them.
3. Choose Sync. The preview shows five machines in their folders. With the plugin's setting
   "Machines to take over" on `all`, a retired sixth comes along.

Change a name or an address in `examples/list_server.rs`, start it again and sync: the connection
follows. Remove a machine and its connection is marked as gone, not deleted.

## Read it

Read the files in this order:

1. `manifest.toml` - what the plugin is, `net_http = { entered = true }` for the one address the
   person enters, the token slot, a limit on the size of an answer and one setting.
2. `src/types.rs` - the contract's shapes as plain Rust, and the trait `Host`: everything the
   plugin asks of rCommander, in one place a test can stand in for.
3. `src/lib.rs` - the logic:
   - `list` reads page after page. A page that does not come fails the call: a list cut short would
     mark every machine after the cut as gone.
   - `page` sends the request. The path is relative and the token a marker, `{{secret:api_token}}`.
   - `read` turns one machine into a host. It reads field by field, so a machine written in an odd
     way costs that machine and not the list.
4. `src/guest.rs` - the translation into the contract, compiled for `wasm32` only. No decision is
   made in it, which is why it has no test.
5. `src/lib_tests.rs` - the logic against the real toy server, over a real socket on a free port,
   and against answers no honest server gives.

## Three decisions worth copying

- **A machine that cannot be used is not simply dropped.** One with an id is handed over with an
  empty address: rCommander leaves it out and counts it, but it has seen the id, and a connection
  made earlier is not marked as gone because an address is missing for a day. Only a machine
  without an id is dropped. The log gets one line with the number of both.
- **Every limit is kept on this side too.** More than 10 000 machines are refused with a message of
  the plugin's own, and a server that claims a million pages is asked once.
- **A setting is compared, not inserted.** The value goes into an address, so only the two the
  plugin knows ever get there.

What the example leaves out: a list that changes while its pages are read can lose a machine
between two of them until the next sync. A server that numbers its versions lets a plugin
notice that and start again.

## Make it yours

Do not copy this folder; it is a member of rCommander's workspace. `rcommander plugin new --type
inventory --out <folder>` writes a crate of your own, with its own id, key and copy of the contract.
Then take from here what you need.

Licence: MIT.
