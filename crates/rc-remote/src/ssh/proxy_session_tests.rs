//! Sessions through the in-process proxies: with and without a login, by a name only the proxy
//! knows, as the first step of a chain - and every failure, with the direct way to the server
//! open beside it.

use std::io;

use tokio::net::TcpListener;

use super::*;
use crate::{
    HOST_KEY_CHANGED,
    testkit::{
        MemoryCredentials, MemoryGate, PASSWORD, PROXY_CHATTER, ProxyConduct, ProxyOptions,
        ServerOptions, TestProxy, TestServer, host_key_a, host_key_b,
    },
};

const KINDS: [ProxyKind; 2] = [ProxyKind::Socks5, ProxyKind::HttpConnect];
/// `.invalid` never resolves (RFC 6761): only the proxy can know it.
const INSIDE: &str = "server.behind-the-proxy.invalid";
const USER: &str = "canary-proxy-user";
const SECRET: &str = "canary-proxy-password";
/// Longer than any test may take: a test that waits for it fails.
const FOREVER: Duration = Duration::from_secs(600);

fn target(host: &str, port: u16) -> SshTarget {
    SshTarget {
        host: host.to_owned(),
        port,
        user: "tester".to_owned(),
    }
}

fn password() -> MemoryCredentials {
    MemoryCredentials {
        password: Some(PASSWORD.to_owned()),
        ..MemoryCredentials::default()
    }
}

fn trusting() -> Arc<MemoryGate> {
    Arc::new(MemoryGate::trusting(&host_key_a()))
}

fn wanting_a_login() -> ProxyOptions {
    ProxyOptions {
        login: Some((USER.to_owned(), SECRET.to_owned())),
        ..ProxyOptions::default()
    }
}

async fn server() -> TestServer {
    TestServer::start(ServerOptions {
        direct_tcpip: true,
        ..ServerOptions::new(host_key_a())
    })
    .await
}

async fn through(proxy: &Proxy, target: &SshTarget) -> Result<SshSession, SshError> {
    SshSession::connect_through(
        proxy,
        target,
        &SessionOptions::default(),
        trusting(),
        &password(),
        &CancellationToken::new(),
    )
    .await
}

/// The failure of a connection to `server`, whose own address the target names: the direct way
/// is open. Nothing may arrive there.
async fn failure(proxy: &Proxy, server: &TestServer) -> SshError {
    let error = through(proxy, &target("127.0.0.1", server.port))
        .await
        .err()
        .expect("no way through");
    assert_eq!(
        server.accepts(),
        0,
        "nothing goes around the proxy: {error}"
    );
    assert!(error.to_string().contains(&proxy.address()), "{error}");
    error
}

async fn works(session: &SshSession) {
    session.open_channel().await.expect("a channel");
}

#[tokio::test]
async fn a_session_runs_through_a_proxy_with_and_without_a_login() {
    for kind in KINDS {
        let server = server().await;
        let open = TestProxy::start(kind, ProxyOptions::default()).await;
        let session = through(&open.route(None), &target("127.0.0.1", server.port))
            .await
            .expect("without a login");
        works(&session).await;
        assert!(open.logins().is_empty());
        let closed = TestProxy::start(kind, wanting_a_login()).await;
        let route = closed.route(Some((USER, SECRET)));
        let session = through(&route, &target("127.0.0.1", server.port))
            .await
            .expect("with a login");
        works(&session).await;
        assert_eq!(closed.logins(), [(USER.to_owned(), SECRET.to_owned())]);
        assert_eq!((open.accepts(), closed.accepts()), (1, 1));
        assert_eq!(server.accepts(), 2);
    }
}

#[tokio::test]
async fn a_name_only_the_proxy_knows_reaches_it_unchanged() {
    for kind in KINDS {
        let server = server().await;
        let options = ProxyOptions {
            names: vec![(INSIDE.to_owned(), server.port)],
            ..ProxyOptions::default()
        };
        let proxy = TestProxy::start(kind, options).await;
        let session = through(&proxy.route(None), &target(INSIDE, 2022))
            .await
            .expect("connected");
        works(&session).await;
        assert_eq!(proxy.targets(), [(INSIDE.to_owned(), 2022)]);
    }
}

#[tokio::test]
async fn the_server_s_banner_may_come_with_the_proxy_s_answer() {
    for kind in KINDS {
        let server = server().await;
        let options = ProxyOptions {
            banner_with_answer: true,
            ..ProxyOptions::default()
        };
        let proxy = TestProxy::start(kind, options).await;
        let session = through(&proxy.route(None), &target("127.0.0.1", server.port))
            .await
            .expect("connected");
        works(&session).await;
    }
}

#[tokio::test]
async fn a_chain_begins_behind_the_proxy() {
    for kind in KINDS {
        let bastion = server().await;
        let goal = server().await;
        let options = ProxyOptions {
            names: vec![(INSIDE.to_owned(), bastion.port)],
            ..ProxyOptions::default()
        };
        let proxy = TestProxy::start(kind, options).await;
        let first = through(&proxy.route(None), &target(INSIDE, 22))
            .await
            .expect("the first hop");
        let session = SshSession::connect_via(
            Arc::new(first),
            &target("127.0.0.1", goal.port),
            &SessionOptions::default(),
            trusting(),
            &password(),
            &CancellationToken::new(),
        )
        .await
        .expect("the target");
        works(&session).await;
        assert_eq!(
            proxy.targets().len(),
            1,
            "the proxy hears of the first hop only"
        );
        assert_eq!(bastion.direct_opens(), 1);
    }
}

#[tokio::test]
async fn a_refusing_proxy_ends_the_setup() {
    for kind in KINDS {
        let server = server().await;
        let options = ProxyOptions {
            conduct: ProxyConduct::Refuse,
            ..ProxyOptions::default()
        };
        let proxy = TestProxy::start(kind, options).await;
        let error = failure(&proxy.route(None), &server).await;
        assert_eq!(error.code(), "proxy_refused");
        let shown = format!("{error} {error:?}");
        assert!(!shown.contains(PROXY_CHATTER), "{shown}");
        assert_eq!(proxy.accepts(), 1, "asked once");
    }
}

#[tokio::test]
async fn a_login_that_is_missing_or_wrong_ends_the_setup() {
    for kind in KINDS {
        let server = server().await;
        let proxy = TestProxy::start(kind, wanting_a_login()).await;
        let missing = failure(&proxy.route(None), &server).await;
        assert_eq!(missing.code(), "proxy_login_required");
        assert!(proxy.logins().is_empty());
        let wrong = failure(&proxy.route(Some((USER, "canary-wrong"))), &server).await;
        assert_eq!(wrong.code(), "proxy_login_refused");
        assert_eq!(proxy.logins().len(), 1, "sent once");
        assert!(proxy.targets().is_empty());
        let shown = format!("{wrong} {wrong:?}");
        assert!(!shown.contains("canary"), "{shown}");
    }
}

#[tokio::test]
async fn a_proxy_that_is_off_ends_the_setup() {
    let closed = {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.expect("bind");
        listener.local_addr().expect("address").port()
    };
    for kind in KINDS {
        let server = server().await;
        let route = Proxy {
            kind,
            host: "127.0.0.1".to_owned(),
            port: closed,
            login: None,
        };
        let error = failure(&route, &server).await;
        assert_eq!(error.code(), "proxy_unreachable");
    }
}

#[tokio::test]
async fn an_answer_that_is_cut_off_too_long_or_wrong_ends_the_setup() {
    let endless = [b"HTTP/1.1 200 OK\r\nX: ".as_slice(), &[b'x'; 20_000]].concat();
    for (kind, answer) in [
        (ProxyKind::Socks5, vec![5]),
        (ProxyKind::Socks5, b"HTTP/1.1 200 OK\r\n\r\n".to_vec()),
        (ProxyKind::Socks5, vec![5, 2]),
        (ProxyKind::HttpConnect, b"HTTP/1.1 200 OK\r\n".to_vec()),
        (ProxyKind::HttpConnect, vec![5, 0]),
        (ProxyKind::HttpConnect, endless),
    ] {
        let server = server().await;
        let options = ProxyOptions {
            conduct: ProxyConduct::Answer(answer),
            ..ProxyOptions::default()
        };
        let proxy = TestProxy::start(kind, options).await;
        let error = failure(&proxy.route(None), &server).await;
        assert_eq!(error.code(), "proxy_protocol", "{error}");
    }
}

/// The connect timeout covers the proxy's answer too, and says it was the proxy.
#[tokio::test]
async fn a_proxy_that_never_answers_runs_into_the_connect_timeout() {
    for kind in KINDS {
        let server = server().await;
        let options = ProxyOptions {
            conduct: ProxyConduct::Stall,
            ..ProxyOptions::default()
        };
        let proxy = TestProxy::start(kind, options).await;
        let options = SessionOptions {
            connect_timeout: Duration::from_millis(200),
            ..SessionOptions::default()
        };
        let error = SshSession::connect_through(
            &proxy.route(None),
            &target("127.0.0.1", server.port),
            &options,
            trusting(),
            &password(),
            &CancellationToken::new(),
        )
        .await
        .err()
        .expect("timed out");
        assert_eq!(error.code(), "proxy_unreachable");
        assert!(error.to_string().contains("no answer within"), "{error}");
        assert_eq!(server.accepts(), 0);
    }
}

#[tokio::test]
async fn a_cancel_ends_the_wait_for_the_proxy() {
    for kind in KINDS {
        let options = ProxyOptions {
            conduct: ProxyConduct::Stall,
            ..ProxyOptions::default()
        };
        let proxy = TestProxy::start(kind, options).await;
        let route = proxy.route(None);
        let to = target(INSIDE, 22);
        let options = SessionOptions {
            connect_timeout: FOREVER,
            ..SessionOptions::default()
        };
        let credentials = password();
        let cancel = CancellationToken::new();
        let connecting =
            SshSession::connect_through(&route, &to, &options, trusting(), &credentials, &cancel);
        let stop = async {
            while proxy.accepts() == 0 {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            cancel.cancel();
        };
        let (session, ()) = tokio::join!(connecting, stop);
        let error = session.err().expect("cancelled");
        assert!(matches!(error, SshError::Cancelled), "{error:?}");
    }
}

/// What a proxy cannot be asked for is refused before it is dialled.
#[tokio::test]
async fn a_target_that_cannot_be_asked_for_never_reaches_the_proxy() {
    for kind in KINDS {
        let proxy = TestProxy::start(kind, ProxyOptions::default()).await;
        let error = through(&proxy.route(None), &target("box\r\nX-Injected: 1", 22))
            .await
            .err()
            .expect("refused");
        assert_eq!(error.code(), "proxy_protocol");
        assert!(!error.to_string().contains("Injected"), "{error}");
        let mut nobody = target("127.0.0.1", 22);
        nobody.user = " ".to_owned();
        let error = through(&proxy.route(None), &nobody)
            .await
            .err()
            .expect("no user");
        assert_eq!(error.code(), "ssh_no_username");
        assert_eq!(proxy.accepts(), 0);
    }
}

/// The key is checked under the server's name, end to end: a proxy that leads elsewhere gets no
/// password of the server.
#[tokio::test]
async fn a_proxy_that_leads_to_another_server_is_noticed() {
    for kind in KINDS {
        let impostor = TestServer::start(ServerOptions::new(host_key_b())).await;
        let options = ProxyOptions {
            names: vec![(INSIDE.to_owned(), impostor.port)],
            ..ProxyOptions::default()
        };
        let proxy = TestProxy::start(kind, options).await;
        let error = through(&proxy.route(None), &target(INSIDE, 22))
            .await
            .err()
            .expect("refused");
        assert_eq!(error.code(), HOST_KEY_CHANGED);
        assert!(
            matches!(&error, SshError::HostKey { host, port: 22, .. } if host == INSIDE),
            "{error:?}"
        );
        assert_eq!(impostor.auth_attempts(), 0);
    }
}

/// What the log takes, readable afterwards.
#[derive(Clone, Default)]
struct Log(Arc<std::sync::Mutex<Vec<u8>>>);

impl io::Write for Log {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.lock().expect("the log").extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[tokio::test]
async fn no_proxy_login_reaches_a_log_line() {
    use base64::{Engine as _, engine::general_purpose::STANDARD};

    let log = Log::default();
    let writer = log.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::TRACE)
        .with_ansi(false)
        .with_writer(move || writer.clone())
        .finish();
    let _guard = tracing::subscriber::set_default(subscriber);
    for kind in KINDS {
        let server = server().await;
        let proxy = TestProxy::start(kind, wanting_a_login()).await;
        let to = target("127.0.0.1", server.port);
        through(&proxy.route(Some((USER, SECRET))), &to)
            .await
            .expect("connected");
        through(&proxy.route(Some((USER, "canary-wrong"))), &to)
            .await
            .err()
            .expect("refused");
    }
    let logged = String::from_utf8_lossy(&log.0.lock().expect("the log")).into_owned();
    assert!(logged.contains("connected through a proxy"), "{logged}");
    let code = STANDARD.encode(format!("{USER}:{SECRET}"));
    assert!(!logged.contains("canary-proxy"), "{logged}");
    assert!(!logged.contains("canary-wrong"), "{logged}");
    assert!(!logged.contains(&code), "{logged}");
}
