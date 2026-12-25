//! Proxies (RC-130-76): a session goes out through the one its connection names, or not at all;
//! what an agent may change of one; and what a change does to an open session.

use rc_remote::{
    OfferedKey,
    testkit::{ProxyConduct, ProxyOptions, TestProxy, TestServer, host_key_a},
    trust,
};
use tokio_util::sync::CancellationToken;

use super::super::jump_test_support::{Bench, free_port};
use super::*;
use crate::{
    Command, ConnectionId, ConnectionPatch, EngineEvent, ProxyDraft, ProxyId, ProxyPatch,
    SecretParam, SshExecRequest, SshState,
};

/// A name no resolver answers (RFC 6761): only the proxy can lead there.
const FAR: &str = "far.invalid";
const PROXY_PASSWORD: &str = "canary-proxy-password";

fn draft(name: &str, port: u16, user: Option<&str>) -> ProxyDraft {
    ProxyDraft {
        name: name.to_owned(),
        kind: ProxyKind::Socks5,
        host: "127.0.0.1".to_owned(),
        port: Some(i64::from(port)),
        username: user.map(str::to_owned),
    }
}

fn set(value: &str) -> Option<ProxySecret> {
    Some(ProxySecret::Set {
        value: SecretParam::from(value),
    })
}

/// A SOCKS5 proxy without a login.
async fn open_proxy() -> TestProxy {
    TestProxy::start(ssh::ProxyKind::Socks5, ProxyOptions::default()).await
}

/// One that takes `me` with [`PROXY_PASSWORD`].
async fn strict_proxy() -> TestProxy {
    let options = ProxyOptions {
        login: Some(("me".to_owned(), PROXY_PASSWORD.to_owned())),
        ..ProxyOptions::default()
    };
    TestProxy::start(ssh::ProxyKind::Socks5, options).await
}

async fn create(bench: &Bench, proxy: ProxyDraft, password: Option<ProxySecret>) -> Proxy {
    let request = SaveProxyRequest {
        fields: ProxyFields::Create { proxy },
        password,
    };
    match bench.engine.dispatch(Command::SaveProxy(request)).await {
        Ok(Outcome::Proxy { proxy }) => proxy,
        other => panic!("a proxy: {other:?}"),
    }
}

fn change(id: ProxyId, patch: ProxyPatch, password: Option<ProxySecret>) -> Command {
    Command::SaveProxy(SaveProxyRequest {
        fields: ProxyFields::Update { id, patch },
        password,
    })
}

async fn choose(bench: &Bench, id: ConnectionId, proxy: i64) -> Result<Outcome, EngineError> {
    bench
        .engine
        .dispatch(Command::UpdateConnection {
            id,
            patch: ConnectionPatch {
                proxy_id: Some(proxy),
                ..ConnectionPatch::default()
            },
        })
        .await
}

/// A connection to the reachable `server` that goes through `proxy`.
async fn behind(bench: &Bench, server: &TestServer, proxy: ProxyId) -> ConnectionId {
    let id = bench.connection("target", server.port, None, true).await;
    choose(bench, id, proxy.0).await.expect("chosen");
    id
}

async fn connect(bench: &Bench, id: ConnectionId) -> Result<Outcome, EngineError> {
    bench.engine.dispatch(Command::ConnectSession { id }).await
}

async fn run(bench: &Bench, id: ConnectionId) -> Result<Outcome, EngineError> {
    let request = SshExecRequest {
        connection_id: id,
        command: "whoami".to_owned(),
        stdin: None,
        timeout_secs: None,
        max_output_bytes: None,
    };
    bench.engine.dispatch(Command::SshExec(request)).await
}

/// The connect of `id` fails with `code`, and `server`, which this computer reaches directly,
/// sees no connection.
async fn never_reaches(bench: &Bench, id: ConnectionId, server: &TestServer, code: &str) {
    let error = connect(bench, id).await.expect_err(code);
    assert_eq!(error.code(), code, "{error:?}");
    let error = run(bench, id).await.expect_err(code);
    assert_eq!(error.code(), code, "a command dials no other way");
    let tested = bench.engine.dispatch(Command::TestConnection { id }).await;
    assert_eq!(tested.expect_err(code).code(), code, "nor does the test");
    assert_eq!(server.accepts(), 0, "{code}: a direct connection was made");
}

#[tokio::test]
async fn a_session_goes_through_its_proxy_which_resolves_the_name() {
    let bench = Bench::new().await;
    let server = Bench::server(false).await;
    for (kind, wire, user) in [
        (ProxyKind::Socks5, ssh::ProxyKind::Socks5, Some("me")),
        (ProxyKind::Socks5, ssh::ProxyKind::Socks5, None),
        (ProxyKind::Http, ssh::ProxyKind::HttpConnect, Some("me")),
    ] {
        let options = ProxyOptions {
            login: user.map(|user| (user.to_owned(), PROXY_PASSWORD.to_owned())),
            names: vec![(FAR.to_owned(), server.port)],
            ..ProxyOptions::default()
        };
        let fake = TestProxy::start(wire, options).await;
        let name = format!("{} {}", kind.as_str(), user.unwrap_or_default());
        let entry = ProxyDraft {
            kind,
            ..draft(&name, fake.port, user)
        };
        let proxy = create(&bench, entry, user.and_then(|_| set(PROXY_PASSWORD))).await;
        let id = bench.connection(&name, server.port, None, false).await;
        let patch = ConnectionPatch {
            host: Some(FAR.to_owned()),
            proxy_id: Some(proxy.id.0),
            ..ConnectionPatch::default()
        };
        bench
            .engine
            .dispatch(Command::UpdateConnection { id, patch })
            .await
            .expect("chosen");
        // The host key stays the server's own, kept under the server's name.
        let offered = OfferedKey::from_public_key(host_key_a().public_key()).expect("a key");
        // The second connection finds the key of the first.
        let _known = trust::trust(&bench.db, FAR, server.port, offered).await;
        match connect(&bench, id).await {
            Ok(Outcome::Session(status)) => assert_eq!(status.state, SshState::Connected),
            other => panic!("connected through {name}: {other:?}"),
        }
        assert_eq!(fake.targets(), [(FAR.to_owned(), server.port)]);
    }
}

/// The test that matters most: the server is there and would answer, the way to it is not.
#[tokio::test]
async fn a_proxy_that_does_not_carry_is_never_passed_by() {
    let bench = Bench::new().await;
    let server = Bench::server(false).await;
    let off = create(&bench, draft("off", free_port(), None), None).await;
    let id = behind(&bench, &server, off.id).await;
    never_reaches(&bench, id, &server, "proxy_unreachable").await;

    let refusing = ProxyOptions {
        conduct: ProxyConduct::Refuse,
        ..ProxyOptions::default()
    };
    let fake = TestProxy::start(ssh::ProxyKind::Socks5, refusing).await;
    let refuses = create(&bench, draft("refuses", fake.port, None), None).await;
    choose(&bench, id, refuses.id.0).await.expect("chosen");
    never_reaches(&bench, id, &server, "proxy_refused").await;

    let nonsense = ProxyOptions {
        conduct: ProxyConduct::Answer(b"SSH-2.0-not-a-proxy\r\n".to_vec()),
        ..ProxyOptions::default()
    };
    let fake = TestProxy::start(ssh::ProxyKind::Socks5, nonsense).await;
    let odd = create(&bench, draft("odd", fake.port, None), None).await;
    choose(&bench, id, odd.id.0).await.expect("chosen");
    never_reaches(&bench, id, &server, "proxy_protocol").await;

    let strict = strict_proxy().await;
    let anonymous = create(&bench, draft("anonymous", strict.port, None), None).await;
    choose(&bench, id, anonymous.id.0).await.expect("chosen");
    never_reaches(&bench, id, &server, "proxy_login_required").await;

    let wrong = create(
        &bench,
        draft("wrong", strict.port, Some("me")),
        set("wrong"),
    )
    .await;
    choose(&bench, id, wrong.id.0).await.expect("chosen");
    never_reaches(&bench, id, &server, "proxy_login_refused").await;
    assert!(strict.targets().is_empty(), "no server was asked for");
}

/// What cannot be read is no reason to go around the proxy either, and nobody is dialled.
#[tokio::test]
async fn a_proxy_whose_password_is_not_to_be_had_ends_the_connect() {
    let bench = Bench::new().await;
    let server = Bench::server(false).await;
    let fake = strict_proxy().await;
    let proxy = create(&bench, draft("office", fake.port, Some("me")), None).await;
    let id = behind(&bench, &server, proxy.id).await;
    never_reaches(&bench, id, &server, "proxy_password_missing").await;

    // A password sealed for another row does not open.
    let vault = bench.engine.vault().expect("a vault");
    let save = ProxySave {
        target: ProxyTarget::Update {
            id: proxy.id,
            patch: &ProxyPatch::default(),
        },
        password: ProxyPassword::Seal,
    };
    let seal = |_row: &str| {
        let elsewhere = field_in(PROXIES_TABLE, SecretKind::Password, "999");
        vault.encrypt_str(&elsewhere, &PROXY_PASSWORD.to_owned().into())
    };
    let sealed = bench.db.save_proxy(&save, seal).await;
    assert!(sealed.is_ok(), "stored");
    never_reaches(&bench, id, &server, "vault_undecryptable").await;

    bench
        .engine
        .dispatch(change(proxy.id, ProxyPatch::default(), set(PROXY_PASSWORD)))
        .await
        .expect("stored");
    bench
        .engine
        .dispatch(Command::LockVault)
        .await
        .expect("locked");
    let mut events = bench.engine.subscribe();
    let error = connect(&bench, id).await.expect_err("locked");
    assert_eq!(error.code(), "vault_locked");
    let asked = std::iter::from_fn(|| events.try_recv().ok()).any(
        |event| matches!(event, EngineEvent::SecretNeeded { secret } if secret.connection == id),
    );
    assert!(asked, "the window asks for the master password");
    assert_eq!((server.accepts(), fake.accepts()), (0, 0));
}

#[tokio::test]
async fn a_proxy_that_is_gone_or_stands_on_an_inner_entry_ends_the_connect() {
    let bench = Bench::new().await;
    let server = Bench::server(true).await;
    let id = bench.connection("target", server.port, None, true).await;
    let mut dangling = bench.db.connection(id).await.expect("there");
    dangling.proxy_id = Some(ProxyId(99));
    let leases = bench.engine.lease_claim();
    let cancel = CancellationToken::new();
    let login = crate::commands::sessions_chain::Login {
        announce: false,
        cancel: &cancel,
        leases: &leases,
        key_alone: false,
    };
    let opened = bench.engine.open_chain(dangling.clone(), login).await;
    assert_eq!(
        opened.map(|_| ()).expect_err("gone").code(),
        "proxy_not_found"
    );
    // The database refuses both on one entry; read all the same, it is no direct connection.
    let first = bench.db.connection(id).await.expect("there");
    let both = bench.engine.proxy_of(&[first], &dangling).await;
    assert_eq!(both.expect_err("both").code(), "proxy_with_jump");
    assert_eq!(server.accepts(), 0);
}

#[tokio::test]
async fn a_chain_goes_out_through_the_proxy_of_its_first_jump_host() {
    let bench = Bench::new().await;
    let bastion = Bench::server(true).await;
    let goal = Bench::server(false).await;
    let fake = open_proxy().await;
    let proxy = create(&bench, draft("office", fake.port, None), None).await;
    let first = bench.connection("bastion", bastion.port, None, true).await;
    choose(&bench, first, proxy.id.0).await.expect("chosen");
    let target = bench
        .connection("target", goal.port, Some(first), true)
        .await;
    run(&bench, target).await.expect("ran");
    assert_eq!(fake.targets(), [("127.0.0.1".to_owned(), bastion.port)]);
    assert_eq!((bastion.accepts(), goal.accepts()), (1, 1));

    // Without the proxy the chain does not start, and says where it stopped.
    let off = ProxyPatch {
        port: Some(i64::from(free_port())),
        ..ProxyPatch::default()
    };
    let off = change(proxy.id, off, None);
    bench.engine.dispatch(off).await.expect("moved");
    let error = connect(&bench, target).await.expect_err("no proxy");
    assert_eq!(error.code(), "proxy_unreachable");
    let EngineError::Hop {
        hop, index, total, ..
    } = &error
    else {
        panic!("named by its hop: {error:?}");
    };
    assert_eq!((hop.as_str(), *index, *total), ("bastion", 1, 2));
    assert_eq!((bastion.accepts(), goal.accepts()), (1, 1));
}

/// A changed address of the proxy is another way, for the connections behind a jump host too.
#[tokio::test]
async fn a_changed_proxy_lets_go_of_the_sessions_through_it() {
    let bench = Bench::new().await;
    let server = Bench::server(false).await;
    let one = open_proxy().await;
    let two = open_proxy().await;
    let proxy = create(&bench, draft("office", one.port, None), None).await;
    let id = behind(&bench, &server, proxy.id).await;
    run(&bench, id).await.expect("ran");

    let renamed = ProxyPatch {
        name: Some("head office".to_owned()),
        ..ProxyPatch::default()
    };
    bench
        .engine
        .dispatch(change(proxy.id, renamed, None))
        .await
        .expect("renamed");
    run(&bench, id).await.expect("ran");
    assert_eq!((one.accepts(), two.accepts()), (1, 0), "a name is no way");

    let moved = ProxyPatch {
        port: Some(i64::from(two.port)),
        ..ProxyPatch::default()
    };
    bench
        .engine
        .dispatch(change(proxy.id, moved, None))
        .await
        .expect("moved");
    assert!(bench.engine.ssh_session(id).is_none(), "let go of");
    run(&bench, id).await.expect("ran");
    assert_eq!((one.accepts(), two.accepts()), (1, 1));

    // Another entry at the same address, then none.
    let twin = create(&bench, draft("twin", two.port, None), None).await;
    choose(&bench, id, twin.id.0).await.expect("chosen");
    assert!(bench.engine.ssh_session(id).is_none());
    run(&bench, id).await.expect("ran");
    choose(&bench, id, 0).await.expect("chosen");
    run(&bench, id).await.expect("ran");
    assert_eq!((one.accepts(), two.accepts(), server.accepts()), (1, 2, 4));
}

#[tokio::test]
async fn an_agent_neither_moves_a_proxy_nor_gives_it_a_password() {
    let bench = Bench::new().await;
    let proxy = create(
        &bench,
        draft("office", 1080, Some("me")),
        set(PROXY_PASSWORD),
    )
    .await;
    let patch = ProxyPatch::default;
    for refused in [
        change(
            proxy.id,
            ProxyPatch {
                host: Some("elsewhere.example.org".to_owned()),
                ..patch()
            },
            None,
        ),
        change(
            proxy.id,
            ProxyPatch {
                port: Some(9),
                ..patch()
            },
            None,
        ),
        change(
            proxy.id,
            ProxyPatch {
                kind: Some(ProxyKind::Http),
                ..patch()
            },
            None,
        ),
        change(
            proxy.id,
            ProxyPatch {
                username: Some("other".to_owned()),
                ..patch()
            },
            None,
        ),
        change(proxy.id, patch(), set("another")),
        change(proxy.id, patch(), Some(ProxySecret::Clear)),
    ] {
        let error = bench.engine.dispatch_mcp(refused).await;
        assert_eq!(error.expect_err("refused").code(), "gui_only");
    }
    let renamed = ProxyPatch {
        name: Some("head office".to_owned()),
        ..patch()
    };
    let Ok(Outcome::Proxy { proxy }) = bench
        .engine
        .dispatch_mcp(change(proxy.id, renamed, None))
        .await
    else {
        panic!("an agent renames");
    };
    assert_eq!((proxy.host.as_str(), proxy.port), ("127.0.0.1", 1080));
    assert!(proxy.has_password);
}

/// A login the kind of proxy cannot carry is refused when it is typed, not at the connect.
#[tokio::test]
async fn a_login_that_can_never_work_is_not_stored() {
    let bench = Bench::new().await;
    let long = "x".repeat(256);
    let http = ProxyDraft {
        kind: ProxyKind::Http,
        ..draft("web", 8080, Some("me"))
    };
    for (proxy, password) in [
        (draft("office", 1080, Some("me")), long.as_str()),
        (draft("office", 1080, Some("me")), "two\nlines"),
        (http.clone(), "two\nlines"),
    ] {
        let request = SaveProxyRequest {
            fields: ProxyFields::Create { proxy },
            password: set(password),
        };
        let refused = bench.engine.dispatch(Command::SaveProxy(request)).await;
        assert_eq!(refused.expect_err("refused").code(), "proxy_login_invalid");
    }
    let stored = create(&bench, http, set(&long)).await;
    assert!(stored.has_password, "HTTP takes a long one");
}

#[tokio::test]
async fn a_proxy_in_use_stays_and_a_duplicate_uses_it_too() {
    let bench = Bench::new().await;
    let proxy = create(&bench, draft("office", 1080, None), None).await;
    let id = bench.connection("target", 22, None, false).await;
    choose(&bench, id, proxy.id.0).await.expect("chosen");
    let Ok(Outcome::Connection { connection: copy }) = bench
        .engine
        .dispatch(Command::DuplicateConnection { id })
        .await
    else {
        panic!("a copy");
    };
    assert_eq!(copy.proxy_id, Some(proxy.id));
    let delete = || Command::DeleteProxy { id: proxy.id };
    let error = bench.engine.dispatch(delete()).await.expect_err("in use");
    assert_eq!(error.code(), "proxy_in_use");
    assert!(error.to_string().contains("target"), "{error}");
    for user in [id, copy.id] {
        choose(&bench, user, 0).await.expect("none");
    }
    bench.engine.dispatch(delete()).await.expect("deleted");
}

/// A waiting transfer tries again when the proxy is only away, and stops asking when it refuses.
#[test]
fn only_a_proxy_that_is_away_is_waited_for() {
    use rc_remote::{SshError, ssh::ProxyFailure};

    let failed = |failure| {
        EngineError::from(SshError::Proxy {
            proxy: "127.0.0.1:1080".to_owned(),
            failure,
        })
    };
    let reason = || "said so".to_owned();
    assert!(!way_refuses(&failed(ProxyFailure::Unreachable {
        reason: reason()
    })));
    for refused in [
        ProxyFailure::LoginRequired,
        ProxyFailure::LoginRefused,
        ProxyFailure::Refused { reason: reason() },
        ProxyFailure::Protocol { reason: reason() },
    ] {
        assert!(way_refuses(&failed(refused)));
    }
    assert!(!way_refuses(&EngineError::VaultLocked));
}
