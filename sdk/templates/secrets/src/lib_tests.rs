use std::collections::HashMap;

use super::types::{
    Failure, FailureKind, Http, HttpResponse, LeaseTarget, SecretField, SourceState,
};
use super::{BRIDGE, LENT_OUT, REASON_REQUIRED, checkin, checkout, get, search, status};

/// A bridge that answers the paths it was given and fails every other request, as a request to a
/// bridge that is not running does.
#[derive(Default)]
struct Bridge {
    answers: HashMap<String, (u16, &'static str)>,
    asked: Vec<String>,
}

impl Bridge {
    fn answering(mut self, path: &str, status: u16, body: &'static str) -> Self {
        self.answers
            .insert(format!("{BRIDGE}{path}"), (status, body));
        self
    }
}

impl Http for Bridge {
    fn get(&mut self, url: &str) -> Result<HttpResponse, Failure> {
        self.asked.push(url.to_owned());
        let (status, body) = self
            .answers
            .get(url)
            .copied()
            .ok_or(Failure::of(FailureKind::Io))?;
        Ok(HttpResponse {
            status,
            body: body.as_bytes().to_vec(),
        })
    }

    /// Answered as a `get` of the same address, the form remembered behind it.
    fn post(&mut self, url: &str, form: &str) -> Result<HttpResponse, Failure> {
        let answer = self.get(url)?;
        self.asked.push(form.to_owned());
        Ok(answer)
    }
}

#[test]
fn the_state_follows_the_bridge() {
    let mut ready = Bridge::default().answering("/status", 200, "ready\n");
    assert_eq!(status(&mut ready), SourceState::Ready);
    let mut locked = Bridge::default().answering("/status", 200, "locked");
    assert_eq!(status(&mut locked), SourceState::Locked);
    assert_eq!(status(&mut Bridge::default()), SourceState::Unreachable);
}

#[test]
fn a_search_reads_one_entry_per_line_up_to_the_limit() {
    let mut bridge = Bridge::default().answering(
        "/search?q=srv%2001",
        200,
        "7c17\tsrv01 root\troot\tssh://srv01\n8d28\tsrv01 backup\n\tno id\n9e39\tthird",
    );
    let found = search(&mut bridge, "srv 01", 2).expect("found");
    assert_eq!(found.len(), 2);
    assert_eq!(found[0].id, "7c17");
    assert_eq!(found[0].user.as_deref(), Some("root"));
    assert_eq!(found[0].url.as_deref(), Some("ssh://srv01"));
    assert_eq!(found[1].title, "srv01 backup");
    assert_eq!(found[1].user, None);
}

#[test]
fn a_value_is_read_by_entry_and_field() {
    let mut bridge = Bridge::default()
        .answering("/secret/7c17/password", 200, "s3cret")
        .answering("/secret/8d28/totp", 404, "");
    assert_eq!(
        get(&mut bridge, "7c17", SecretField::Password).expect("value"),
        "s3cret"
    );
    assert_eq!(
        get(&mut bridge, "8d28", SecretField::Totp)
            .expect_err("missing")
            .kind,
        FailureKind::NotFound
    );
    assert_eq!(
        get(&mut bridge, "a/b", SecretField::Password)
            .expect_err("not answered")
            .kind,
        FailureKind::Io
    );
    assert!(
        bridge
            .asked
            .last()
            .is_some_and(|url| url.ends_with("/secret/a%2Fb/password"))
    );
}

#[test]
fn a_secret_is_lent_for_a_server_and_given_back() {
    let mut bridge = Bridge::default()
        .answering(
            "/checkout/7c17/password",
            200,
            "lease 1\t1763546400\tadm-7\ns3cret",
        )
        .answering("/checkin/lease%201", 200, "");
    let target = LeaseTarget {
        host: "srv01".to_owned(),
        address: Some("10.0.0.8".to_owned()),
        port: 22,
        user: None,
    };
    let field = SecretField::Password;
    let lent =
        checkout(&mut bridge, "7c17", field, Some("disk full"), Some(&target)).expect("lent");
    assert_eq!(lent.id, "lease 1");
    assert!(lent.value == "s3cret");
    assert_eq!(lent.user.as_deref(), Some("adm-7"));
    assert_eq!(lent.expires, Some(1_763_546_400));
    assert_eq!(
        bridge.asked.last().map(String::as_str),
        Some("host=srv01&port=22&address=10.0.0.8&reason=disk%20full")
    );
    checkin(&mut bridge, &lent.id).expect("back");
}

#[test]
fn a_lease_without_an_end_or_an_account_has_none() {
    let mut bridge = Bridge::default().answering("/checkout/7c17/totp", 200, "9\t\t\n123456");
    let lent = checkout(&mut bridge, "7c17", SecretField::Totp, None, None).expect("lent");
    assert_eq!((lent.user, lent.expires), (None, None));
}

#[test]
fn a_refused_checkout_says_why() {
    for (status, body, code) in [
        (409, "", Some(LENT_OUT)),
        (428, "", Some(REASON_REQUIRED)),
        (500, "", None),
        (200, "no lease", None),
    ] {
        let mut bridge = Bridge::default().answering("/checkout/7c17/password", status, body);
        let refused = checkout(&mut bridge, "7c17", SecretField::Password, None, None)
            .err()
            .expect("refused");
        assert_eq!(refused.code.as_deref(), code, "{status}");
    }
}

/// What is back already needs no second try; what the system did not take does.
#[test]
fn only_a_lease_that_is_still_out_fails_to_go_back() {
    let mut bridge = Bridge::default()
        .answering("/checkin/gone", 404, "")
        .answering("/checkin/kept", 500, "");
    checkin(&mut bridge, "gone").expect("back already");
    assert!(checkin(&mut bridge, "kept").is_err());
}
