# Live ClamAV tests (RC-130-60)

The virus check's ClamAV client (`crates/rc-scan/src/clamd.rs`) against a real `clamd`: a finding, no
finding, a content over each of clamd's limits, an encrypted zip and what clamd tells about itself.
The tests are `clamd::live::` in `crates/rc-scan/src/clamd/live_tests.rs`, all `#[ignore]`d: a normal
test run never needs Docker, and `scripts/check.sh` never runs them.

```bash
scripts/live-servers/clamd/run.sh             # start clamd, run every live test, remove it
scripts/live-servers/clamd/run.sh encrypted   # only the tests whose name contains "encrypted"
scripts/live-tests.sh clamd                   # the same, with the check that nothing is left
```

The container is `rc-live-clamd`, the image pinned by digest. It has no network, no capabilities, a
read-only root and 512 MB at most. Its one signature is the hash of the EICAR test pattern; ClamAV's
own database is not fetched. The tests put the pattern together in memory, so no file holds it.

clamd listens on a socket in a folder that only the user may enter, below `$XDG_RUNTIME_DIR` or the
home folder: the client refuses a socket below `/tmp`, where everybody may write. The folder has the
same path in the container, so `clamd.conf` is the server's configuration and the client's.
