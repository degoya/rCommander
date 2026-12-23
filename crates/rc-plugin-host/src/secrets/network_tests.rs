//! A secret source at an address the person entered (RC-130-11): its requests go there and
//! nowhere else, its access reaches that server alone, and nothing it answers carries the access
//! back out; a source on this machine keeps its loopback port and nothing more.

use rc_plugin_api::secrets::{LeaseTarget, SecretField};
use rc_plugin_types::{Failure, FailureKind};
use secrecy::{ExposeSecret as _, SecretString};
use tokio::{
    io::{AsyncReadExt as _, AsyncWriteExt as _},
    net::TcpListener,
    sync::mpsc,
};

use super::{Duration, Network, Url};
use crate::{
    SecretsOptions, SecretsPlugin,
    failure::codes,
    manifest::{PluginManifest, parse_manifest},
    test_fixtures::secrets_manifest_text,
    testbed::{
        self,
        secrets::{
            EntryData, Export, LENT, SecretsBed, entry_bytes, failure_with_params,
            get_with_headers, ok_grant,
        },
    },
};

const TOKEN: &str = "canary-token-5521";

/// A source with `net_http = { entered = true }` and the slot `token`; it lends as well.
fn manifest() -> PluginManifest {
    let text = secrets_manifest_text(None, "\n[secrets]\ncheckout = true\n").replace(
        "[capabilities]",
        "[capabilities]\nnet_http = { entered = true }\nsecrets = [\"token\"]",
    );
    parse_manifest(text.as_bytes()).expect("a manifest")
}

fn options(address: Option<&str>) -> SecretsOptions {
    SecretsOptions {
        address: address.map(str::to_owned),
        secrets: vec![
            ("token".to_owned(), SecretString::from(TOKEN)),
            // Not a slot of the manifest: dropped.
            ("other".to_owned(), SecretString::from("canary-other")),
        ],
        ..SecretsOptions::default()
    }
}

fn source(bed: &SecretsBed, address: Option<&str>) -> SecretsPlugin {
    SecretsPlugin::new(&manifest(), &bed.build(), options(address)).expect("a secret source")
}

/// A server on a free loopback port answering each request with `body`, or with the request
/// itself; the port and the requests it saw.
async fn serve(body: Option<&'static str>) -> (u16, mpsc::UnboundedReceiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let port = listener.local_addr().expect("address").port();
    let (sender, seen) = mpsc::unbounded_channel();
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let mut request = Vec::new();
            let mut buffer = [0_u8; 1024];
            while !request.windows(4).any(|window| window == b"\r\n\r\n") {
                match stream.read(&mut buffer).await {
                    Ok(read) if read > 0 => request.extend_from_slice(&buffer[..read]),
                    _ => break,
                }
            }
            let request = String::from_utf8_lossy(&request).into_owned();
            let body = body.unwrap_or(&request);
            let answer = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(answer.as_bytes()).await;
            let _ = sender.send(request);
        }
    });
    (port, seen)
}

/// `get` answering what `GET <url>` with `Authorization: Bearer {{secret:<slot>}}` answers.
fn reading(url: &str, slot: &str) -> SecretsBed {
    let mut bed = SecretsBed::new();
    let method = bed.data(b"GET");
    let url = bed.data(url.as_bytes());
    let name = bed.data(b"Authorization");
    let value = bed.data(format!("Bearer {{{{secret:{slot}}}}}").as_bytes());
    let headers = bed.data(&testbed::list_bytes(&[name, value]));
    bed.body(Export::Get, get_with_headers(method, url, (headers.0, 1)))
}

async fn get(source: &SecretsPlugin) -> Result<SecretString, Failure> {
    source.get("7c17", SecretField::Password).await
}

fn records(source: &SecretsPlugin) -> String {
    format!(
        "{:?}",
        source.execution_log().records(&source.identity().id)
    )
}

/// The canary: the plugin wrote the marker, the server the person approved got the value, and
/// nobody else did.
#[tokio::test]
async fn the_access_reaches_the_approved_server_only() {
    let (port, mut seen) = serve(Some("from-the-vault")).await;
    let address = format!("http://127.0.0.1:{port}/");
    let bed = reading(&format!("{address}v1/secret"), "token");
    assert!(!bed.core_text().contains(TOKEN));
    let vault = source(&bed, Some(&address));
    let value = get(&vault).await.expect("the secret");
    assert_eq!(value.expose_secret(), "from-the-vault");
    let request = seen.recv().await.expect("the request");
    assert!(request.contains(&format!("Bearer {TOKEN}")), "{request}");
    assert!(!records(&vault).contains(TOKEN), "{}", records(&vault));

    // The same request with another address approved never leaves.
    let elsewhere = source(&bed, Some("https://vault.example.net/"));
    let failure = get(&elsewhere).await.expect_err("denied");
    assert_eq!(failure.kind, FailureKind::AccessDenied);
    assert!(seen.try_recv().is_err(), "nothing reached the server");
}

/// A slot the manifest does not name is not filled, though a value was handed over.
#[tokio::test]
async fn a_slot_the_manifest_does_not_name_stays_empty() {
    let (port, mut seen) = serve(Some("from-the-vault")).await;
    let address = format!("http://127.0.0.1:{port}/");
    let vault = source(&reading(&address, "other"), Some(&address));
    assert!(get(&vault).await.is_err());
    assert!(seen.try_recv().is_err(), "nothing reached the server");
}

/// A server that sends the access back hands it to nobody: the answer is refused whole, never
/// used as a connection's password.
#[tokio::test]
async fn an_echoed_access_is_no_secret() {
    let (port, _seen) = serve(None).await;
    let address = format!("http://localhost:{port}/");
    let vault = source(&reading(&address, "token"), Some(&address));
    let failure = get(&vault).await.expect_err("refused");
    assert_eq!(failure.code(), Some(codes::PLUGIN_BAD_OUTPUT));
    assert!(!format!("{failure:?}").contains(TOKEN));
    assert!(!records(&vault).contains(TOKEN));
}

/// The plugin itself never gets to read the access: in what the server sends back it is masked, and
/// the mask is no secret either.
#[tokio::test]
async fn an_echoed_access_is_masked_before_the_source_reads_it() {
    let address = Url::parse("https://vault.example.net/").expect("an address");
    let network = Network::new(
        &manifest(),
        &options(Some(address.as_str())),
        Duration::from_secs(1),
    )
    .expect("a network");
    let grant = network.grant().expect("a grant");
    assert!(grant.masks_answers());
    assert!(network.holds_access(&format!("Bearer {TOKEN}")));
    assert!(network.holds_access(&grant.mask(&format!("Bearer {TOKEN}"))));
    assert!(!network.holds_access("from-the-vault"));
}

/// Not set up, or set up on a port no plugin reaches: every request is denied. An address in
/// clear over the network builds nothing.
#[tokio::test]
async fn without_an_allowed_address_nothing_is_reached() {
    let (port, mut seen) = serve(Some("from-the-vault")).await;
    let address = format!("http://127.0.0.1:{port}/");
    let bed = reading(&address, "token");
    let failure = get(&source(&bed, None)).await.expect_err("denied");
    assert_eq!(failure.kind, FailureKind::AccessDenied);

    let refused = SecretsPlugin::new(
        &manifest(),
        &bed.build(),
        SecretsOptions {
            refused_ports: vec![port],
            ..options(Some(&address))
        },
    )
    .expect("a source");
    let failure = get(&refused).await.expect_err("denied");
    assert_eq!(failure.kind, FailureKind::AccessDenied);
    assert!(seen.try_recv().is_err(), "nothing reached the server");

    let clear = SecretsPlugin::new(
        &manifest(),
        &bed.build(),
        options(Some("http://vault.example.net/")),
    );
    assert_eq!(
        clear.err().as_ref().and_then(Failure::code),
        Some(codes::PLUGIN_HTTP_DENIED)
    );
}

/// A source on this machine ignores an address: its loopback port stays all it reaches.
#[tokio::test]
async fn a_loopback_source_is_unchanged() {
    let (port, _seen) = serve(Some("from-the-bridge")).await;
    let (other, mut unseen) = serve(Some("elsewhere")).await;
    let bridge = |url: &str| {
        let mut bed = SecretsBed::new();
        let method = bed.data(b"GET");
        let url = bed.data(url.as_bytes());
        let bed = bed.body(Export::Get, get_with_headers(method, url, (0, 0)));
        SecretsPlugin::new(
            &crate::test_fixtures::secrets_manifest(Some(port)),
            &bed.build(),
            options(Some(&format!("http://127.0.0.1:{other}/"))),
        )
        .expect("a source")
    };
    let value = get(&bridge(&format!("http://localhost:{port}/")))
        .await
        .expect("the secret");
    assert_eq!(value.expose_secret(), "from-the-bridge");
    assert!(
        get(&bridge(&format!("http://127.0.0.1:{other}/")))
            .await
            .is_err()
    );
    assert!(unseen.try_recv().is_err());
}

/// A plugin that learned its access all the same (an answer that carried it) cannot place it in
/// a title, an id, a lease or an account.
#[tokio::test]
async fn an_answer_never_carries_the_access() {
    let address = Some("https://vault.example.net/");
    let entry = |bed: &mut SecretsBed, id: &str| {
        let id = bed.data(id.as_bytes());
        let title = bed.data(format!("srv {TOKEN}").as_bytes());
        let list = entry_bytes(&[EntryData {
            id,
            title,
            user: Some(title),
            url: Some(title),
        }]);
        testbed::ok_pair((bed.data(&list).0, 1))
    };
    let mut bed = SecretsBed::new();
    let body = entry(&mut bed, "7c17");
    let shown = source(&bed.body(Export::Search, body), address);
    let found = shown.search("srv", 10).await.expect("entries");
    assert!(!format!("{found:?}").contains(TOKEN), "{found:?}");
    assert!(found[0].title.contains("[redacted]"));

    let mut bed = SecretsBed::new();
    let body = entry(&mut bed, TOKEN);
    let refused = source(&bed.body(Export::Search, body), address);
    let failure = refused.search("srv", 10).await.expect_err("refused");
    assert_eq!(failure.code(), Some(codes::PLUGIN_BAD_OUTPUT));

    let target = LeaseTarget {
        host: "web-01".to_owned(),
        address: None,
        port: 22,
        user: None,
    };
    for (id, value, user) in [
        (TOKEN, LENT, "deploy"),
        ("lease-1", TOKEN, "deploy"),
        ("lease-1", LENT, TOKEN),
    ] {
        let mut bed = SecretsBed::new();
        let texts = [id, value, user].map(|text| bed.data(text.as_bytes()));
        let lends = ok_grant(texts[0], texts[1], Some(texts[2]), None);
        let lender = source(&bed.body(Export::CheckoutFor, lends), address);
        let failure = lender
            .checkout("7c17", SecretField::Password, None, &target)
            .await
            .expect_err("refused");
        assert_eq!(failure.code(), Some(codes::PLUGIN_BAD_OUTPUT));
        assert!(!records(&lender).contains(TOKEN), "{}", records(&lender));
    }
}

/// What a source says of its failure is shown with the plugin's own text: the access is masked in
/// every parameter of a search before anybody reads it. A call for a secret answers no parameter
/// at all, and its code is not in the record.
#[tokio::test]
async fn a_failure_never_carries_the_access() {
    for export in [Export::Search, Export::Get, Export::CheckoutFor] {
        let mut bed = SecretsBed::new();
        let code = bed.data(b"vault.token_expired");
        let name = bed.data(b"token");
        let value = bed.data(format!("<{TOKEN}>").as_bytes());
        let params = bed.data(&testbed::list_bytes(&[name, value]));
        let lease = matches!(export, Export::CheckoutFor);
        let bed = bed.body(export, failure_with_params(2, code, (params.0, 1), lease));
        let source = source(&bed, Some("https://vault.example.net/"));
        let target = LeaseTarget {
            host: "srv".to_owned(),
            address: None,
            port: 22,
            user: None,
        };
        let failure = match export {
            Export::Search => source.search("srv", 10).await.err(),
            Export::Get => get(&source).await.err(),
            _ => source
                .checkout("acct-17", SecretField::Password, None, &target)
                .await
                .err(),
        };
        let failure = failure.expect("it fails");
        assert_eq!(failure.code(), Some("vault.token_expired"), "{export:?}");
        let recorded = records(&source).contains("token_expired");
        if matches!(export, Export::Search) {
            let shown = failure.params.get("token").expect("the parameter");
            assert!(shown.starts_with('<') && shown.ends_with('>'), "{shown}");
            assert!(recorded);
        } else {
            assert!(failure.params.is_empty(), "{failure:?}");
            assert!(!recorded, "{}", records(&source));
        }
        assert!(!format!("{failure:?}").contains(TOKEN), "{failure:?}");
    }
}
