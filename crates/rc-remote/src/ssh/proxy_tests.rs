//! Both protocols byte for byte, over a pipe instead of a socket: what is sent, what is taken
//! from the answer and what is not, and every answer that is none.

use base64::{Engine as _, engine::general_purpose::STANDARD};
use tokio::io::DuplexStream;

use super::*;

const PORT: u16 = 22;
/// The answers of a SOCKS5 proxy that takes no login: the method, then the open connection.
const NO_LOGIN: &[u8] = &[5, 0];
const OPENED: &[u8] = &[5, 0, 0, 1, 10, 0, 0, 1, 4, 56];
/// How long the messages of a client without a login are.
const GREETING: usize = 3;
const BANNER: &[u8] = b"SSH-2.0-test\r\n";

fn proxy(kind: ProxyKind, login: Option<(&str, &str)>) -> Proxy {
    Proxy {
        kind,
        host: "gate".to_owned(),
        port: 1080,
        login: login.map(|(user, password)| ProxyLogin {
            user: user.to_owned(),
            password: SecretString::from(password),
        }),
    }
}

/// What the proxy waits for, in bytes, and what it answers then.
type Step<'a> = (usize, &'a [u8]);

/// What came of one talk.
struct Talk {
    outcome: Result<(), ProxyFailure>,
    /// Every byte the proxy received.
    sent: Vec<u8>,
    /// What a successful client can still read: the server's bytes.
    left: Vec<u8>,
}

/// The proxy's side: for each step reads that many bytes, then answers; closes after the last
/// and reads what else comes. A client that is gone ends it.
async fn play(mut end: DuplexStream, steps: &[Step<'_>]) -> Vec<u8> {
    let mut sent = Vec::new();
    for (count, answer) in steps {
        let count = u64::try_from(*count).expect("small");
        let _ = (&mut end).take(count).read_to_end(&mut sent).await;
        if end.write_all(answer).await.is_err() {
            break;
        }
    }
    let _ = end.shutdown().await;
    let _ = end.read_to_end(&mut sent).await;
    sent
}

/// Talks to a proxy that plays `steps`, over a pipe that holds `buffer` bytes.
async fn talk(proxy: &Proxy, host: &str, buffer: usize, steps: &[Step<'_>]) -> Talk {
    let request = Request::new(proxy, host, PORT).expect("a request");
    let (mut near, far) = tokio::io::duplex(buffer);
    let client = async move {
        let outcome = request.run(&mut near).await;
        let mut left = Vec::new();
        if outcome.is_ok() {
            near.read_to_end(&mut left).await.expect("the rest");
        }
        (outcome, left)
    };
    let ((outcome, left), sent) = tokio::join!(client, play(far, steps));
    Talk {
        outcome,
        sent,
        left,
    }
}

/// Talks HTTP; the proxy answers the whole request, `length` bytes, with `answer`.
async fn over_http(login: Option<(&str, &str)>, length: usize, answer: &[u8]) -> Talk {
    let proxy = proxy(ProxyKind::HttpConnect, login);
    talk(&proxy, "box", 1 << 16, &[(length, answer)]).await
}

fn reason(outcome: Result<(), ProxyFailure>) -> String {
    match outcome {
        Err(ProxyFailure::Protocol { reason }) => reason,
        other => panic!("not a protocol failure: {other:?}"),
    }
}

fn refused(proxy: &Proxy, host: &str) -> String {
    reason(Request::new(proxy, host, PORT).map(|_| ()))
}

#[tokio::test]
async fn socks5_sends_the_name_as_a_name() {
    let proxy = proxy(ProxyKind::Socks5, None);
    let steps: [Step<'_>; 2] = [(GREETING, NO_LOGIN), (13, OPENED)];
    let talk = talk(&proxy, "inside", 1024, &steps).await;
    assert_eq!(talk.outcome, Ok(()));
    let mut expected = vec![5, 1, 0, 5, 1, 0, 3, 6];
    expected.extend_from_slice(b"inside\x00\x16");
    assert_eq!(talk.sent, expected);
}

#[tokio::test]
async fn socks5_sends_an_address_as_an_address() {
    let proxy = proxy(ProxyKind::Socks5, None);
    let steps: [Step<'_>; 2] = [(GREETING, NO_LOGIN), (10, OPENED)];
    let four = talk(&proxy, "192.0.2.7", 1024, &steps).await;
    assert_eq!(four.sent[GREETING..], [5, 1, 0, 1, 192, 0, 2, 7, 0, 22]);
    let steps: [Step<'_>; 2] = [(GREETING, NO_LOGIN), (22, OPENED)];
    let six = talk(&proxy, "2001:db8::1", 1024, &steps).await;
    let mut expected = vec![5, 1, 0, 4, 0x20, 0x01, 0x0d, 0xb8];
    expected.extend_from_slice(&[0; 11]);
    expected.extend_from_slice(&[1, 0, 22]);
    assert_eq!(six.sent[GREETING..], expected);
}

/// The answer's address may have three lengths; the byte after it is the server's.
#[tokio::test]
async fn socks5_leaves_the_banner_behind_the_answer() {
    let proxy = proxy(ProxyKind::Socks5, None);
    let six = [&[5_u8, 0, 0, 4][..], &[0; 18]].concat();
    let name = [&[5_u8, 0, 0, 3, 4][..], b"gate", &[4, 56]].concat();
    for opened in [OPENED, &six, &name] {
        let answer = [opened, BANNER].concat();
        // Once in one write, once one byte at a time.
        for buffer in [1024, 1] {
            let steps: [Step<'_>; 2] = [(GREETING, NO_LOGIN), (10, &answer)];
            let talk = talk(&proxy, "box", buffer, &steps).await;
            assert_eq!(talk.outcome, Ok(()), "{opened:?}");
            assert_eq!(talk.left, BANNER, "{opened:?}");
        }
    }
}

#[tokio::test]
async fn socks5_logs_in_only_when_the_proxy_picks_it() {
    let proxy = proxy(ProxyKind::Socks5, Some(("anna", "pw")));
    let steps: [Step<'_>; 3] = [(4, &[5, 2]), (9, &[1, 0]), (10, OPENED)];
    let asked = talk(&proxy, "box", 1024, &steps).await;
    assert_eq!(asked.outcome, Ok(()));
    assert_eq!(asked.sent[..4], [5, 2, 0, 2]);
    assert_eq!(asked.sent[4..13], *b"\x01\x04anna\x02pw");
    let steps: [Step<'_>; 2] = [(4, NO_LOGIN), (10, OPENED)];
    let open = talk(&proxy, "box", 1024, &steps).await;
    assert_eq!(open.outcome, Ok(()));
    assert_eq!(open.sent[4..], *b"\x05\x01\x00\x03\x03box\x00\x16");
}

#[tokio::test]
async fn socks5_names_what_became_of_the_login() {
    let without = proxy(ProxyKind::Socks5, None);
    let with = proxy(ProxyKind::Socks5, Some(("anna", "pw")));
    let wanted = talk(&without, "box", 64, &[(3, &[5, 0xff])]).await;
    assert_eq!(wanted.outcome, Err(ProxyFailure::LoginRequired));
    let wrong = talk(&with, "box", 64, &[(4, &[5, 2]), (9, &[1, 1])]).await;
    assert_eq!(wrong.outcome, Err(ProxyFailure::LoginRefused));
    let none = talk(&with, "box", 64, &[(4, &[5, 0xff])]).await;
    assert!(matches!(none.outcome, Err(ProxyFailure::Refused { .. })));
    assert_eq!(none.sent.len(), 4, "no login was sent");
    // User and password without having been offered, and GSSAPI.
    for (proxy, method) in [(&without, 2), (&without, 1), (&with, 1)] {
        let greeting = if proxy.login.is_some() { 4 } else { 3 };
        let talk = talk(proxy, "box", 64, &[(greeting, &[5, method])]).await;
        assert!(reason(talk.outcome).contains("not offered"));
        assert_eq!(talk.sent.len(), greeting, "nothing follows");
    }
}

#[tokio::test]
async fn socks5_refuses_every_answer_that_is_none() {
    let plain = proxy(ProxyKind::Socks5, None);
    let with = proxy(ProxyKind::Socks5, Some(("anna", "pw")));
    let cases: [(&Proxy, &[Step<'_>]); 7] = [
        (&plain, &[(3, &[4, 0])]),
        (&plain, &[(3, b"HTTP/1.1 400 Bad Request\r\n\r\n")]),
        (&plain, &[(3, &[5])]),
        (&plain, &[(3, NO_LOGIN), (10, &[5, 0, 0, 1, 10, 0])]),
        (&plain, &[(3, NO_LOGIN), (10, &[5, 0, 0, 9, 10, 0, 0, 1])]),
        (&plain, &[(3, NO_LOGIN), (10, &[4, 0, 0, 1, 10, 0, 0, 1])]),
        (&with, &[(4, &[5, 2]), (9, &[5, 0])]),
    ];
    for (proxy, steps) in cases {
        reason(talk(proxy, "box", 64, steps).await.outcome);
    }
}

#[tokio::test]
async fn socks5_says_why_the_server_was_not_reached() {
    let proxy = proxy(ProxyKind::Socks5, None);
    for (reply, words) in [(2, "rules"), (5, "refused"), (99, "SOCKS5 answer 99")] {
        // Some proxies end the answer early once it is a refusal.
        let answer = [5, reply, 0, 1];
        let steps: [Step<'_>; 2] = [(GREETING, NO_LOGIN), (10, &answer)];
        match talk(&proxy, "box", 64, &steps).await.outcome {
            Err(ProxyFailure::Refused { reason }) => assert!(reason.contains(words), "{reason}"),
            other => panic!("{other:?}"),
        }
    }
}

#[tokio::test]
async fn http_connects_by_name_and_address() {
    for (host, authority) in [
        ("inside.example", "inside.example:22"),
        ("192.0.2.7", "192.0.2.7:22"),
        ("2001:db8::1", "[2001:db8::1]:22"),
    ] {
        let expected = format!("CONNECT {authority} HTTP/1.1\r\nHost: {authority}\r\n\r\n");
        let proxy = proxy(ProxyKind::HttpConnect, None);
        let steps: [Step<'_>; 1] = [(expected.len(), b"HTTP/1.1 200 OK\r\n\r\n")];
        let talk = talk(&proxy, host, 1024, &steps).await;
        assert_eq!(talk.outcome, Ok(()));
        assert_eq!(String::from_utf8_lossy(&talk.sent), expected);
    }
}

#[tokio::test]
async fn http_sends_the_login_with_the_request() {
    let code = STANDARD.encode("anna:p:w");
    let expected = format!(
        "CONNECT box:22 HTTP/1.1\r\nHost: box:22\r\nProxy-Authorization: Basic {code}\r\n\r\n"
    );
    let talk = over_http(
        Some(("anna", "p:w")),
        expected.len(),
        b"HTTP/1.1 200 OK\r\n\r\n",
    )
    .await;
    assert_eq!(talk.outcome, Ok(()));
    assert_eq!(String::from_utf8_lossy(&talk.sent), expected);
}

#[tokio::test]
async fn http_leaves_the_banner_behind_the_answer() {
    let proxy = proxy(ProxyKind::HttpConnect, None);
    for head in [
        "HTTP/1.1 200 Connection established\r\n\r\n",
        "HTTP/1.0 200\r\nVia: x\r\nContent-Length: 5\r\n\r\n",
        "HTTP/1.1 299 Fine\n\n",
    ] {
        let answer = [head.as_bytes(), BANNER].concat();
        for buffer in [1024, 1] {
            let talk = talk(&proxy, "box", buffer, &[(41, &answer)]).await;
            assert_eq!(talk.outcome, Ok(()), "{head}");
            assert_eq!(talk.left, BANNER, "{head}");
        }
    }
}

#[tokio::test]
async fn http_tells_a_refusal_by_its_number_only() {
    let answer = b"HTTP/1.1 407 who are you\r\nX: chatter\r\n\r\nchatter";
    let wanted = over_http(None, 41, answer).await;
    assert_eq!(wanted.outcome, Err(ProxyFailure::LoginRequired));
    let wrong = over_http(Some(("a", "b")), 41, answer).await;
    assert_eq!(wrong.outcome, Err(ProxyFailure::LoginRefused));
    for status in ["100", "302", "403", "502"] {
        let answer = format!("HTTP/1.1 {status} chatter\r\nX: chatter\r\n\r\nchatter");
        let talk = over_http(None, 41, answer.as_bytes()).await;
        assert_eq!(
            talk.outcome,
            Err(ProxyFailure::Refused {
                reason: format!("HTTP status {status}")
            })
        );
    }
}

#[tokio::test]
async fn http_refuses_every_answer_that_is_none() {
    let cases: [&[u8]; 9] = [
        b"",
        b"\x05\x00",
        b"SSH-2.0-test\r\n",
        b"HTTP/2 200 OK\r\n\r\n",
        b"HTTP/1.1 20 OK\r\n\r\n",
        b"HTTP/1.1 2000 OK\r\n\r\n",
        b"HTTP/1.1 +20 OK\r\n\r\n",
        b"HTTP/1.1 200 OK\r\nVia: x\r\n",
        b"\r\nHTTP/1.1 200 OK\r\n\r\n",
    ];
    for answer in cases {
        reason(over_http(None, 41, answer).await.outcome);
    }
}

#[tokio::test]
async fn an_http_answer_has_an_upper_bound() {
    let start = "HTTP/1.1 200 OK\r\nX: ";
    let end = "\r\n\r\n";
    let filled = |size: usize| {
        let fill = "x".repeat(size - start.len() - end.len());
        format!("{start}{fill}{end}").into_bytes()
    };
    let most = over_http(None, 41, &filled(http::MAX_ANSWER)).await;
    assert_eq!(most.outcome, Ok(()));
    let more = over_http(None, 41, &filled(http::MAX_ANSWER + 1)).await;
    assert!(reason(more.outcome).contains("8 KiB"));
}

/// Nothing is connected for these: the request cannot be put together.
#[test]
fn a_name_that_would_split_the_request_is_refused() {
    for kind in [ProxyKind::Socks5, ProxyKind::HttpConnect] {
        let proxy = proxy(kind, None);
        for host in [
            "",
            "box\r\nX-Injected: 1",
            "box\nx",
            "box\0",
            "box x",
            "box\tx",
            "box:80",
            "user@box",
            "box/x",
            "[box]",
        ] {
            let why = refused(&proxy, host);
            assert!(why.contains("the server's name"), "{host:?}: {why}");
        }
    }
}

#[test]
fn a_socks5_name_has_255_bytes_at_most() {
    let proxy = proxy(ProxyKind::Socks5, None);
    assert!(Request::new(&proxy, &"x".repeat(255), PORT).is_ok());
    assert!(refused(&proxy, &"x".repeat(256)).contains("255"));
}

#[test]
fn a_login_the_protocol_cannot_carry_is_refused_without_naming_it() {
    let long = "canary".repeat(43);
    for (user, password) in [
        ("", "canary"),
        ("canary", ""),
        (long.as_str(), "canary"),
        ("canary", long.as_str()),
    ] {
        let why = refused(&proxy(ProxyKind::Socks5, Some((user, password))), "box");
        assert!(why.contains("1 to 255") && !why.contains("canary"), "{why}");
    }
    for (user, password) in [
        ("canary:x", "canary"),
        ("canary\r\n", "canary"),
        ("canary", "canary\r\nX: 1"),
    ] {
        let why = refused(
            &proxy(ProxyKind::HttpConnect, Some((user, password))),
            "box",
        );
        assert!(!why.contains("canary"), "{why}");
    }
    let most = "x".repeat(255);
    let full = proxy(ProxyKind::Socks5, Some((most.as_str(), most.as_str())));
    assert!(Request::new(&full, "box", PORT).is_ok());
}

#[test]
fn debug_and_the_error_show_no_login() {
    let proxy = proxy(ProxyKind::Socks5, Some(("canary-user", "canary-password")));
    let shown = format!("{proxy:?} {}", proxy.failed(ProxyFailure::LoginRefused));
    assert!(!shown.contains("canary"), "{shown}");
    assert!(
        shown.contains("the proxy gate:1080 did not accept"),
        "{shown}"
    );
}

#[test]
fn an_ipv6_proxy_is_named_in_brackets() {
    let mut proxy = proxy(ProxyKind::Socks5, None);
    proxy.host = "::1".to_owned();
    assert_eq!(proxy.address(), "[::1]:1080");
}
