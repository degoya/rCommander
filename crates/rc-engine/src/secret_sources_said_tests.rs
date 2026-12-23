//! A secret source's failure in the plugin's own words (RC-130-11): the text of its locales
//! reaches whoever asked - a search, a test, a login over SSH or FTP - without the access or a
//! secret in it; a code without a text and the host's own keep rCommander's.

use rc_plugin_host::testbed::{
    TRAP, list_bytes,
    secrets::{Export, SecretsBed, failure_with_params},
};
use rc_remote::{
    ftp::test_server::{Options as FtpOptions, TestServer as FtpServer},
    testkit::{ServerOptions, TestServer, host_key_a},
};

use super::test_setup::{ADDRESS, LENDING, Setup, TOKEN};
use crate::{Command, ConnectionKind, EngineError};

const SOURCE: &str = "plugin:019d0000-0000-7000-8000-0000000000b3";
const CODE: &str = "019d0000-0000-7000-8000-0000000000b3.token_expired";
/// What stands for a parameter of a call that hands out a secret.
const WITHHELD: &str = "\u{2026}";
const TEXT: &str = "The token {token} has expired";

/// A source whose `export` fails with `code`, and the access itself as the parameter `token`.
fn failing(export: Export, code: &str) -> SecretsBed {
    let mut bed = SecretsBed::new();
    let [code, name, value] = [code, "token", TOKEN].map(|text| bed.data(text.as_bytes()));
    let params = bed.data(&list_bytes(&[name, value]));
    let lease = matches!(export, Export::Checkout | Export::CheckoutFor);
    // 2 is `access-denied`.
    bed.body(export, failure_with_params(2, code, (params.0, 1), lease))
}

/// The source of `bed` with its access, and [`TEXT`] for [`CODE`] among its texts.
async fn setup(bed: &SecretsBed, extra: &str, kind: ConnectionKind, port: u16) -> Setup {
    let texts = serde_json::json!({ "codes": { CODE: TEXT } }).to_string();
    let locales = [("en".to_owned(), texts.into_bytes())];
    let setup = Setup::speaking(bed, (extra, &locales), kind, port).await;
    setup.save(ADDRESS, true, TOKEN).await.expect("approved");
    setup
}

/// `error` says [`TEXT`] behind the plugin's name with `token` for the parameter; its message,
/// which log lines carry, says none of it.
fn says_so(error: &EngineError, token: &str) {
    assert_eq!(error.code(), "secret_source_failed", "{error}");
    let words = error.plugin_words().expect("its own words");
    assert_eq!(words.plugin, "Test source");
    assert_eq!(words.text, format!("The token {token} has expired"));
    assert!(!format!("{error:?}").contains(TOKEN));
    assert!(!error.to_string().contains("has expired"), "{error}");
}

#[tokio::test]
async fn a_search_says_what_the_plugin_says() {
    let bed = failing(Export::Search, CODE);
    let setup = setup(&bed, "", ConnectionKind::Ssh, 22).await;
    let search = Command::SearchSecretSource {
        source: SOURCE.to_owned(),
        query: "db".to_owned(),
    };
    let error = setup.engine.dispatch(search).await.expect_err("it fails");
    says_so(&error, "[redacted]");
    assert!(!setup.stored("has expired"), "the text is in the database");
}

/// A plain source is asked in the middle of the login, one that lends before it starts.
#[tokio::test]
async fn an_ssh_login_says_what_the_plugin_says() {
    let server = TestServer::start(ServerOptions::new(host_key_a())).await;
    for (export, extra) in [(Export::Get, ""), (Export::CheckoutFor, LENDING)] {
        let bed = failing(export, CODE);
        let setup = setup(&bed, extra, ConnectionKind::Ssh, server.port).await;
        setup.trust(server.port).await;
        says_so(&setup.connect().await.expect_err("no secret"), WITHHELD);
        let test = Command::TestConnection {
            id: setup.connection,
        };
        says_so(
            &setup.engine.dispatch(test).await.expect_err("no secret"),
            WITHHELD,
        );
    }
}

#[tokio::test]
async fn an_ftp_login_says_what_the_plugin_says() {
    let server = FtpServer::start(FtpOptions::default()).await;
    let bed = failing(Export::Get, CODE);
    let setup = setup(&bed, "", ConnectionKind::Ftp, server.port).await;
    let Err(error) = setup.engine.open_ftp(setup.connection, true).await else {
        panic!("no password, no login");
    };
    says_so(&error, WITHHELD);
}

/// A code the plugin has no text for, and one of the host's, which no package can have a text for.
/// The first is said nowhere: a plugin could name anything in it.
#[tokio::test]
async fn any_other_code_keeps_rcommanders_text() {
    let unknown = failing(
        Export::Get,
        "019d0000-0000-7000-8000-0000000000b3.canary-8842",
    );
    let crashed = SecretsBed::new().body(Export::Get, TRAP);
    for (bed, code) in [(unknown, "plugin_failed"), (crashed, "plugin_crashed")] {
        let setup = setup(&bed, "", ConnectionKind::Ssh, 22).await;
        let error = setup.secret(true).await.expect_err("it fails");
        assert_eq!(error.code(), "secret_source_failed");
        assert!(error.plugin_words().is_none(), "{error:?}");
        assert!(error.to_string().contains(&format!("({code})")), "{error}");
        assert!(!format!("{error:?}").contains("canary"), "{error:?}");
    }
}
