//! A secret lent for a server (contract 0.9.0, RC-130-11): `checkout-for` is asked in place of
//! `checkout` and told the target; an earlier source is asked as before and learns nothing of it;
//! the account a source lends is a plain login name, or the lease is refused and given back.

use rc_plugin_api::secrets::{LeaseTarget, SecretField};
use rc_plugin_types::Failure;
use secrecy::ExposeSecret as _;

use super::{SecretsOptions, SecretsPlugin};
use crate::{
    failure::codes,
    manifest::parse_manifest,
    test_fixtures::secrets_manifest_text,
    testbed::{
        TRAP,
        secrets::{Export, LEASE_ID, LENT, SecretsBed, grant_echoing_target},
    },
};

const LENDING: &str = "\n[secrets]\ncheckout = true\n";

/// The manifest of a lending source of contract `api`.
fn manifest(api: &str) -> crate::PluginManifest {
    let text = secrets_manifest_text(None, LENDING).replace(
        &format!("api_version = \"{}\"", rc_plugin_api::API_VERSION),
        &format!("api_version = \"{api}\""),
    );
    parse_manifest(text.as_bytes()).expect("a lending source's manifest")
}

fn lending(bed: &SecretsBed) -> SecretsPlugin {
    SecretsPlugin::new(
        &manifest(rc_plugin_api::API_VERSION),
        &bed.build(),
        SecretsOptions::default(),
    )
    .expect("a lending source")
}

fn target() -> LeaseTarget {
    LeaseTarget {
        host: "web-01.example.net".to_owned(),
        address: Some("192.0.2.17".to_owned()),
        port: 2222,
        user: Some("deploy".to_owned()),
    }
}

async fn lend(source: &SecretsPlugin) -> Result<super::Lease, Failure> {
    source
        .checkout("7c17", SecretField::Password, None, &target())
        .await
}

fn records(source: &SecretsPlugin) -> String {
    format!(
        "{:?}",
        source.execution_log().records(&source.identity().id)
    )
}

/// `checkout` crashes, so only `checkout-for` can have answered; it was told the host, the
/// address, the port and the user exactly.
#[tokio::test]
async fn a_source_of_the_contract_is_told_the_target() {
    for (address, expected) in [(false, "web-01.example.net"), (true, "192.0.2.17")] {
        let mut bed = SecretsBed::new();
        let id = bed.data(LEASE_ID.as_bytes());
        let source = lending(
            &bed.body(Export::Checkout, TRAP)
                .body(Export::CheckoutFor, grant_echoing_target(id, address)),
        );
        assert!(source.lends_for_target());
        let lease = lend(&source).await.expect("lent");
        assert_eq!(lease.value.expose_secret(), expected);
        assert_eq!(lease.user.as_deref(), Some("deploy"));
        assert_eq!(lease.expires, Some(2222));
        source.checkin(&lease.id).await.expect("taken back");
    }
}

/// A source of the contract before is asked `checkout`, whatever the target; it lends no account.
#[tokio::test]
async fn an_earlier_source_is_asked_as_before() {
    let source = SecretsPlugin::new(
        &manifest("0.8.0"),
        &SecretsBed::new().contract("0.8.0").build(),
        SecretsOptions::default(),
    )
    .expect("a 0.8.0 source");
    assert!(source.lends());
    assert!(!source.lends_for_target());
    let lease = lend(&source).await.expect("lent");
    assert_eq!(lease.value.expose_secret(), LENT);
    assert_eq!(lease.user, None);
    assert!(
        !records(&source).contains("checkout-for"),
        "{}",
        records(&source)
    );
}

/// A component whose exports carry the contract's version but not its `checkout-for` is refused
/// when it lends, and runs when it does not.
#[test]
fn a_lender_of_the_contract_has_to_export_it() {
    let mut component = SecretsBed::new().contract("0.8.0").build();
    let (old, new) = (b"0.8.0", rc_plugin_api::API_VERSION.as_bytes());
    assert_eq!(old.len(), new.len(), "the names keep their length");
    for at in 0..component.len() - old.len() {
        if component[at..].starts_with(old) {
            component[at..at + new.len()].copy_from_slice(new);
        }
    }
    let refused = SecretsPlugin::new(
        &manifest(rc_plugin_api::API_VERSION),
        &component,
        SecretsOptions::default(),
    );
    assert_eq!(
        refused.err().as_ref().and_then(Failure::code),
        Some(codes::PLUGIN_INVALID)
    );
    let plain = parse_manifest(secrets_manifest_text(None, "").as_bytes()).expect("a manifest");
    let plain = SecretsPlugin::new(&plain, &component, SecretsOptions::default())
        .expect("a source that does not lend");
    assert!(!plain.lends_for_target());
}

#[tokio::test]
async fn an_account_is_a_plain_login_name() {
    for name in [
        "deploy",
        "svc-web.01",
        "_apt",
        "7of9",
        "svc-web@corp.example.net",
        "CORP\\svc-web",
    ] {
        let source = lending(&SecretsBed::new().lending_account(name, None));
        let lease = lend(&source).await.expect("lent");
        assert_eq!(lease.user.as_deref(), Some(name));
    }
    let long = "x".repeat(129);
    for name in [
        "",
        " ",
        "root ",
        "root\n",
        "root\0",
        "-oProxyCommand=x",
        ".hidden",
        "root@",
        "@corp.example.net",
        "root@corp@example.net",
        "root@-oProxyCommand",
        "corp\\\\root",
        "corp\\root@example.net",
        "root:pw",
        "corp\\",
        "a/b",
        "$(id)",
        "r\u{f6}\u{f6}t",
        "root\u{202e}",
        long.as_str(),
    ] {
        let source = lending(&SecretsBed::new().lending_account(name, None));
        let failure = lend(&source).await.expect_err("refused");
        assert_eq!(failure.code(), Some(codes::PLUGIN_BAD_OUTPUT), "{name:?}");
        let records = records(&source);
        assert!(records.contains("checkin"), "given back: {records}");
        assert!(!records.contains(LENT), "{records}");
    }
}

/// An end that has passed is the clocks' business; one past the calendar is no answer.
#[tokio::test]
async fn an_end_is_a_time_there_is() {
    let passed = lending(&SecretsBed::new().lending_until(1));
    assert_eq!(lend(&passed).await.expect("lent").expires, Some(1));
    for end in [253_402_300_800, u64::MAX] {
        let source = lending(&SecretsBed::new().lending_until(end));
        let failure = lend(&source).await.expect_err("refused");
        assert_eq!(failure.code(), Some(codes::PLUGIN_BAD_OUTPUT), "{end}");
    }
}
