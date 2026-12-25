//! The proxies against real ones in Docker (`scripts/live-servers/proxy/run.sh`): Dante for
//! SOCKS5 and Tinyproxy for HTTP CONNECT, each with a login and without, and an OpenSSH server
//! behind them that only their network can name. Without the script's environment every test says
//! so and does nothing.

use tokio::net::lookup_host;

use super::*;
use crate::testkit::{MemoryCredentials, MemoryGate};

/// What `run.sh` exports.
struct Live {
    /// The first port: SOCKS5 open, SOCKS5 with a login, HTTP open, HTTP with a login.
    base: u16,
    /// The SSH server's name in the containers' network.
    server: String,
    /// The `SHA256:` fingerprint of its ed25519 key.
    fingerprint: String,
    user: String,
    password: String,
}

fn live() -> Option<Live> {
    let var = |name: &str| std::env::var(name).ok().filter(|value| !value.is_empty());
    let Some(base) = var("RC_LIVE_PROXY_PORT_BASE") else {
        eprintln!("skipped: scripts/live-servers/proxy/run.sh sets RC_LIVE_PROXY_PORT_BASE");
        return None;
    };
    Some(Live {
        base: base.parse().expect("a port"),
        server: var("RC_LIVE_PROXY_SERVER").expect("RC_LIVE_PROXY_SERVER"),
        fingerprint: var("RC_LIVE_PROXY_FINGERPRINT").expect("RC_LIVE_PROXY_FINGERPRINT"),
        user: var("RC_LIVE_PROXY_USER").expect("RC_LIVE_PROXY_USER"),
        password: var("RC_LIVE_PROXY_PASSWORD").expect("RC_LIVE_PROXY_PASSWORD"),
    })
}

impl Live {
    fn open(&self, kind: ProxyKind) -> Proxy {
        Proxy {
            kind,
            host: "127.0.0.1".to_owned(),
            port: match kind {
                ProxyKind::Socks5 => self.base,
                ProxyKind::HttpConnect => self.base + 2,
            },
            login: None,
        }
    }

    /// The proxy that wants a login, given `password`; none when it is `None`.
    fn closed(&self, kind: ProxyKind, password: Option<&str>) -> Proxy {
        let open = self.open(kind);
        Proxy {
            port: open.port + 1,
            login: password.map(|password| ProxyLogin {
                user: self.user.clone(),
                password: SecretString::from(password),
            }),
            ..open
        }
    }

    async fn connect(&self, proxy: &Proxy, port: u16) -> Result<SshSession, SshError> {
        let target = SshTarget {
            host: self.server.clone(),
            port,
            user: self.user.clone(),
        };
        let credentials = MemoryCredentials {
            password: Some(self.password.clone()),
            ..MemoryCredentials::default()
        };
        SshSession::connect_through(
            proxy,
            &target,
            &SessionOptions::default(),
            Arc::new(MemoryGate::trusting_fingerprint(&self.fingerprint)),
            &credentials,
            &CancellationToken::new(),
        )
        .await
    }
}

const KINDS: [ProxyKind; 2] = [ProxyKind::Socks5, ProxyKind::HttpConnect];

#[tokio::test]
#[ignore = "needs scripts/live-servers/proxy/run.sh"]
async fn a_session_runs_through_real_proxies() {
    let Some(live) = live() else { return };
    let resolved = lookup_host((live.server.as_str(), 22)).await.is_ok();
    assert!(!resolved, "this machine must not know the server");
    for kind in KINDS {
        for proxy in [live.open(kind), live.closed(kind, Some(&live.password))] {
            let session = live
                .connect(&proxy, 22)
                .await
                .unwrap_or_else(|error| panic!("{proxy:?}: {error}"));
            session.open_channel().await.expect("a channel");
            session.disconnect().await;
        }
    }
}

#[tokio::test]
#[ignore = "needs scripts/live-servers/proxy/run.sh"]
async fn real_proxies_tell_a_missing_and_a_wrong_login() {
    let Some(live) = live() else { return };
    for kind in KINDS {
        for (password, code) in [
            (None, "proxy_login_required"),
            (Some("not-the-password"), "proxy_login_refused"),
        ] {
            let proxy = live.closed(kind, password);
            let error = live.connect(&proxy, 22).await.err().expect("refused");
            assert_eq!(error.code(), code, "{error}");
        }
    }
}

/// Nothing listens on the server's port 23.
#[tokio::test]
#[ignore = "needs scripts/live-servers/proxy/run.sh"]
async fn real_proxies_tell_a_server_they_do_not_reach() {
    let Some(live) = live() else { return };
    for kind in KINDS {
        let proxy = live.open(kind);
        let error = live.connect(&proxy, 23).await.err().expect("refused");
        assert_eq!(error.code(), "proxy_refused", "{error}");
    }
}
