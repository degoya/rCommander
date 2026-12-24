# Live S3 tests (RC-130-10)

The bundled plugin `plugins/s3-storage` against a real server: Garage, one node in Docker. The suite
is `plugins/s3-storage/tests/live_s3/`: folders and odd names, a listing over more than one page,
reading from a position, a file in parts and one stopped halfway, a new file that must not replace
one, renaming, and what a wrong key, bucket and region answer. Opt-in: the tests are `#[ignore]`,
skip themselves without the server, and `scripts/check.sh` never runs them.

```bash
scripts/live-servers/s3/run.sh             # start the server, run every live test, remove the server
scripts/live-servers/s3/run.sh parts       # only the tests whose name contains "parts"
scripts/live-tests.sh s3                   # the same, with the check that nothing is left
```

Three suites run:

- the plugin's own, natively: `curl --aws-sigv4` signs its requests;
- rCommander's signature: `crates/rc-plugin-host/src/http/signed_live_tests.rs`;
- the built plugin in the engine, set up with its form and used by jobs:
  `crates/rc-engine/src/plugin_connections_live_tests.rs`, and beside it a folder of the bucket
  checked for viruses by a scripted scanner (`plugin_connections_live_scan_tests.rs`, RC-130-65).

| File | What it is |
| --- | --- |
| `garage.toml` | The server's configuration: region `garage`, no key in it |
| `run.sh` | The run, as above |

The container is `rc-test-s3`, the image pinned by digest, on 127.0.0.1:39000 only
(`RC_LIVE_S3_PORT`). It runs unprivileged in a rootless Docker (`RC_LIVE_S3_ROOTFUL=1` accepts
another one, for a CI runner that is thrown away), without capabilities, its root read-only and its
data in a tmpfs, with 512 MB at most and without the Docker socket. Its keys are made up for each run
and go with it.

Needs Docker, wasm-tools (`scripts/lib/tool-versions.sh`) and a curl with `--aws-sigv4` (7.75 or later).
