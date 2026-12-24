//! The logic against the example's own server, over a real socket: what goes over the wire is what
//! `examples/cabinet_server.rs` reads, and nothing here is a stand-in for it.

use std::{
    io::{self, Read as _, Write as _},
    net::{SocketAddr, TcpStream},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use super::types::{
    Failure, FailureKind, Grant, Http, HttpResponse, LeaseTarget, SecretField, SourceState,
};
use super::{
    CABINET, LOCKED, NO_ANSWER, REASON_REQUIRED, checkin, checkout_for, get, loan_minutes, search,
    status,
};

#[path = "../examples/cabinet_server.rs"]
#[allow(
    dead_code,
    reason = "the tests start the server themselves; its `main` is the example's"
)]
mod server;

/// What rCommander's `http` is to the component: requests to the granted port and no other - here
/// the test's own server stands behind it.
struct Wire(SocketAddr);

impl Http for Wire {
    fn send(&mut self, method: &str, url: &str, body: &str) -> Result<HttpResponse, Failure> {
        let path = url.strip_prefix(CABINET).expect("only the granted port");
        exchange(self.0, method, path, body).map_err(|_| Failure::coded(FailureKind::Io, NO_ANSWER))
    }
}

/// A cabinet that is not running: every request fails.
struct Nobody;

impl Http for Nobody {
    fn send(&mut self, _: &str, _: &str, _: &str) -> Result<HttpResponse, Failure> {
        Err(Failure::coded(FailureKind::Io, NO_ANSWER))
    }
}

/// A cabinet that refuses every request.
struct Refusing;

impl Http for Refusing {
    fn send(&mut self, _: &str, _: &str, _: &str) -> Result<HttpResponse, Failure> {
        Ok(HttpResponse {
            status: 500,
            body: Vec::new(),
        })
    }
}

fn exchange(address: SocketAddr, method: &str, path: &str, body: &str) -> io::Result<HttpResponse> {
    let broken = || io::Error::from(io::ErrorKind::InvalidData);
    let mut stream = TcpStream::connect(address)?;
    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
    let request = format!(
        "{method} {path} HTTP/1.1\r\nHost: localhost\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(request.as_bytes())?;
    let mut answer = Vec::new();
    stream.read_to_end(&mut answer)?;
    let end = answer
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .ok_or_else(broken)?;
    let head = String::from_utf8_lossy(&answer[..end]).into_owned();
    let status = head
        .split_whitespace()
        .nth(1)
        .and_then(|status| status.parse().ok())
        .ok_or_else(broken)?;
    Ok(HttpResponse {
        status,
        body: answer[end + 4..].to_vec(),
    })
}

fn cabinet(locked: bool) -> Wire {
    let listener = server::listen(0).expect("a free port");
    let address = listener.local_addr().expect("a bound port");
    std::thread::spawn(move || server::Cabinet::new(locked).serve(&listener));
    Wire(address)
}

fn target() -> LeaseTarget {
    LeaseTarget {
        host: "harbour.example.net".to_owned(),
        address: Some("192.0.2.7".to_owned()),
        port: 22,
        user: Some("warden".to_owned()),
    }
}

fn borrow(http: &mut Wire, field: SecretField, reason: Option<&str>) -> Result<Grant, Failure> {
    checkout_for(http, 15, "k2", field, reason, &target())
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("after 1970")
        .as_secs()
}

#[test]
fn the_state_follows_the_cabinet() {
    assert_eq!(status(&mut cabinet(false)), SourceState::Ready);
    assert_eq!(status(&mut cabinet(true)), SourceState::Locked);
    assert_eq!(status(&mut Nobody), SourceState::Unreachable);
}

#[test]
fn a_search_answers_titles_and_never_a_value() {
    let mut http = cabinet(false);
    let found = search(&mut http, "LIGHT", 10).expect("an answer");
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].id, "k2");
    assert_eq!(found[0].title, "Lighthouse");
    assert_eq!(found[0].user.as_deref(), Some("keeper"));
    assert_eq!(
        found[0].url.as_deref(),
        Some("ssh://lighthouse.example.net")
    );
    let all = search(&mut http, "", 10).expect("an answer");
    assert_eq!(all.len(), 3);
    assert!(!format!("{all:?}").contains("invented"));
    assert_eq!(search(&mut http, "", 2).expect("an answer").len(), 2);
    assert!(
        search(&mut http, "a&b=c/%?", 10)
            .expect("an answer")
            .is_empty()
    );
}

#[test]
fn every_field_is_read_by_its_name() {
    let mut http = cabinet(false);
    for (id, field, value) in [
        ("k1", SecretField::Password, "invented harbour word"),
        (
            "k2",
            SecretField::PrivateKey,
            "an invented key,\nof two lines\n",
        ),
        ("k2", SecretField::Passphrase, "invented lighthouse phrase"),
        ("k3", SecretField::Totp, "000000"),
    ] {
        assert_eq!(get(&mut http, id, field).as_deref(), Ok(value), "{id}");
    }
    for (id, field) in [
        ("k1", SecretField::Totp),
        ("k9", SecretField::Password),
        // An id is one segment of the path, whatever it holds.
        ("../status", SecretField::Password),
    ] {
        let missing = get(&mut http, id, field).expect_err("nothing there");
        assert_eq!(missing, Failure::of(FailureKind::NotFound), "{id}");
    }
}

#[test]
fn a_loan_has_an_account_and_an_end_and_is_given_back() {
    let mut http = cabinet(false);
    let before = now();
    let first = borrow(&mut http, SecretField::PrivateKey, Some("change 12 & 13"));
    let first = first.expect("lent");
    assert!(first.value == "an invented key,\nof two lines\n");
    assert_eq!(first.user.as_deref(), Some("guest-1"));
    let end = first.expires.expect("an end");
    assert!((before + 15 * 60..=now() + 15 * 60).contains(&end));

    let second = borrow(&mut http, SecretField::Passphrase, Some("the same day"));
    let second = second.expect("lent");
    assert_ne!(second.id, first.id);
    assert_eq!(second.user.as_deref(), Some("guest-2"));

    assert_eq!(checkin(&mut http, &first.id), Ok(()));
    // Known no more: back already, so there is nothing to try again.
    assert_eq!(checkin(&mut http, &first.id), Ok(()));
    assert_eq!(checkin(&mut http, "never lent"), Ok(()));
    assert_eq!(checkin(&mut http, &second.id), Ok(()));
}

/// Nobody there, or an answer that is no yes: the key may still be out, and only a failure makes
/// rCommander try again.
#[test]
fn a_loan_that_may_still_be_out_is_a_failure() {
    let failed = Failure::coded(FailureKind::Io, NO_ANSWER);
    assert_eq!(checkin(&mut Nobody, "loan-1"), Err(failed));
    assert_eq!(checkin(&mut Refusing, "loan-1"), Err(failed));
}

#[test]
fn without_a_reason_the_person_is_asked_for_one() {
    let mut http = cabinet(false);
    let wanted = Failure::coded(FailureKind::AccessDenied, REASON_REQUIRED);
    for reason in [None, Some("  ")] {
        let refused = borrow(&mut http, SecretField::Passphrase, reason).expect_err("refused");
        assert_eq!(refused, wanted);
    }
}

#[test]
fn a_locked_cabinet_says_so() {
    let mut http = cabinet(true);
    let locked = Failure::coded(FailureKind::AccessDenied, LOCKED);
    assert_eq!(search(&mut http, "gate", 10), Err(locked));
    assert_eq!(get(&mut http, "k1", SecretField::Password), Err(locked));
    let lent = borrow(&mut http, SecretField::Passphrase, Some("a reason"));
    assert_eq!(lent.expect_err("refused"), locked);
    assert_eq!(checkin(&mut http, "loan-1"), Err(locked));
}

/// An answer the plugin does not understand is a failure, never half a loan.
#[test]
fn a_loan_without_its_lines_is_bad_data() {
    struct Fixed(&'static str);
    impl Http for Fixed {
        fn send(&mut self, _: &str, _: &str, _: &str) -> Result<HttpResponse, Failure> {
            Ok(HttpResponse {
                status: 200,
                body: self.0.as_bytes().to_vec(),
            })
        }
    }
    for body in [
        "",
        "loan: 1\nuntil: 5",
        "until: 5\n\nvalue",
        "loan: 1\nuntil: soon\n\nvalue",
    ] {
        let answer = checkout_for(
            &mut Fixed(body),
            15,
            "k1",
            SecretField::Password,
            Some("a reason"),
            &target(),
        );
        assert_eq!(
            answer.expect_err("refused").kind,
            FailureKind::BadData,
            "{body:?}"
        );
    }
}

#[test]
fn a_loan_shows_no_value_when_it_is_printed() {
    let grant = Grant {
        id: "loan-1".to_owned(),
        value: "invented word".to_owned(),
        user: None,
        expires: None,
    };
    let shown = format!("{grant:?}");
    assert!(shown.contains("loan-1") && !shown.contains("invented"));
}

/// The setting, the port and the codes stand in two places each: the manifest or the catalogue, and
/// the code.
#[test]
fn the_code_agrees_with_the_manifest_and_the_catalogue() {
    let manifest = include_str!("../manifest.toml");
    assert!(manifest.contains("net_http = { loopback = 8741 }"));
    assert!(CABINET.ends_with(":8741"));
    assert!(manifest.contains("default = \"60\""));
    assert_eq!(loan_minutes(None), 60);
    assert_eq!(loan_minutes(Some("240")), 240);
    let english = include_str!("../locales/en.json");
    for code in [LOCKED, NO_ANSWER] {
        assert!(english.contains(&format!("\"{code}\"")), "{code}");
    }
}
