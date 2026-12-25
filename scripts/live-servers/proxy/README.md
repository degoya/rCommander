# Live proxy tests (RC-130-76)

SSH through real proxies: Dante for SOCKS5 and Tinyproxy for HTTP `CONNECT`, each once without a login
and once with user name and password, in front of an OpenSSH server. The tests log in through all four,
and check a missing login, a wrong one and a server the proxy does not reach. They are
`ssh::proxy::live::` in `crates/rc-remote/src/ssh/proxy_live_tests.rs`, all `#[ignore]`d: a normal test
run never needs Docker, and `scripts/check.sh` never runs them.

```bash
scripts/live-servers/proxy/run.sh           # start everything, run every live test, remove it
scripts/live-servers/proxy/run.sh login     # only the tests whose name contains "login"
```

| Container | What it is | Port on 127.0.0.1 |
| --- | --- | --- |
| `rc-live-proxy-ssh` | OpenSSH, reached as `ssh.rc-live-proxy.invalid` in the containers' network | none |
| `rc-live-proxy-socks` | Dante without a login | 2231 |
| `rc-live-proxy-socks-login` | Dante with a login | 2232 |
| `rc-live-proxy-http` | Tinyproxy without a login | 2233 |
| `rc-live-proxy-http-login` | Tinyproxy with a login | 2234 |

`RC_LIVE_PROXY_PORT_BASE` moves the ports. All five run the one image of the `Dockerfile`, on the
network `rc-live-proxy-net`. The SSH server has no port on this machine, and its name does not resolve
here: a test that gets in went through a proxy that looked the name up itself. The user `tester` and its
password `rc-live-dummy` are dummy values. Every container and the network are removed at the end, after
a failure or Ctrl+C too.
