//! The connection kind (RC-130-09): its component is linked with its own interfaces and no others,
//! reads the form but no secret, and reaches the entered address through the host's signature.

use std::sync::Arc;

use rc_plugin_api::filesystem::WriteMode;
use rc_plugin_types::Failure;
use secrecy::SecretString;

use super::{
    super::tests::{nobody, open},
    ConnectionOptions, ConnectionPlugin,
};
use crate::{
    BytesSource, FilesystemOptions, FilesystemPlugin, MemorySink,
    failure::codes,
    http::fake_s3::{FakeS3, KEY_ID, REGION, SECRET, TOKEN, reply},
    manifest::{PluginManifest, parse_manifest},
    test_fixtures::{connection_manifest_text, filesystem_manifest},
    testbed::{
        connection::{as_answer, field, receive, send},
        err_failure,
        filesystem::{Export, FilesystemBed, NOT_FOUND},
        inventory::{echo_answer, request},
        ok_unit,
    },
};

fn manifest() -> PluginManifest {
    parse_manifest(connection_manifest_text().as_bytes()).expect("a manifest")
}

fn plugin(bed: &FilesystemBed) -> ConnectionPlugin {
    ConnectionPlugin::new(&manifest(), &bed.build(), FilesystemOptions::default())
        .expect("a connection plugin")
}

fn options(address: &str) -> ConnectionOptions {
    let secret = |slot: &str, value: &str| (slot.to_owned(), SecretString::from(value.to_owned()));
    ConnectionOptions {
        address: Some(address.to_owned()),
        fields: vec![
            ("region".to_owned(), REGION.to_owned()),
            ("bucket".to_owned(), String::new()),
            ("undeclared".to_owned(), "x".to_owned()),
        ],
        secrets: vec![
            secret("access_key", KEY_ID),
            secret("secret_key", SECRET),
            secret("session_token", TOKEN),
        ],
        ..ConnectionOptions::default()
    }
}

fn at(server: &FakeS3) -> ConnectionOptions {
    options(&format!("http://127.0.0.1:{}/", server.port))
}

fn connected(bed: &FilesystemBed, options: ConnectionOptions) -> FilesystemPlugin {
    plugin(bed).connect(options).expect("connected")
}

fn refusal(result: Result<FilesystemPlugin, Failure>) -> String {
    let failure = result.err().expect("refused");
    failure.code().expect("a code").to_owned()
}

/// The fields a person filled in; an empty one, one the manifest does not name and a secret slot
/// are none.
#[tokio::test]
async fn the_form_is_read_and_no_secret_with_it() {
    let mut bed = FilesystemBed::connection();
    let region = bed.data(b"region");
    let body: String = [
        field(region, Some(u32::try_from(REGION.len()).expect("short"))),
        field(bed.data(b"bucket"), None),
        field(bed.data(b"undeclared"), None),
        field(bed.data(b"secret_key"), None),
        ok_unit(),
    ]
    .concat();
    let tree = connected(
        &bed.body(Export::Mkdir, body),
        options("https://x.example.net/"),
    );
    let mut session = open(&tree).await;
    session.mkdir(&nobody(), "/new").await.expect("as expected");
}

#[tokio::test]
async fn a_file_goes_out_signed_and_comes_back() {
    let server = FakeS3::start(|seen| match (seen.verify(), seen.method.as_str()) {
        (Ok(()), "GET") => reply("200 OK", "", b"contents"),
        (Ok(()), _) => reply("200 OK", "", b""),
        (Err(why), _) => reply("403 Forbidden", "", why.as_bytes()),
    })
    .await;
    let mut bed = FilesystemBed::connection();
    let (put, url) = (bed.data(b"PUT"), bed.data(b"/bucket/a%20b"));
    let bed = bed
        .body(Export::Write, send(put, url, 5))
        .body(Export::Read, receive(url, 8));
    let tree = connected(&bed, at(&server));
    assert_eq!(tree.identity().plugin_type, "connection");
    let mut session = open(&tree).await;
    let source = Arc::new(BytesSource::new("a b", b"hello".to_vec()));
    session
        .write(&nobody(), "/a b", WriteMode::CreateNew, source)
        .await
        .expect("sent");
    let sink = MemorySink::new();
    let read = session
        .read(&nobody(), "/a b", 0, Some(8), Box::new(sink.clone()))
        .await
        .expect("received");
    assert_eq!(read, 8);
    assert_eq!(sink.contents(), b"contents");
    let seen = server.requests();
    assert_eq!(seen.len(), 2);
    assert_eq!(seen[0].body, b"hello");
    assert!(seen.iter().all(|seen| seen.target == "/bucket/a%20b"));
}

/// Neither what a server repeats nor what the plugin says itself carries a secret out.
#[tokio::test]
async fn a_failure_carries_no_secret() {
    let said = format!("{KEY_ID} signs with {SECRET} and {TOKEN}");
    let answer = said.clone();
    let server = FakeS3::start(move |_| reply("403 Forbidden", "", answer.as_bytes())).await;
    for own_words in [false, true] {
        let mut bed = FilesystemBed::connection();
        let (get, url) = (bed.data(b"GET"), bed.data(b"/bucket"));
        let (level, key) = (bed.data(b"info"), bed.data(b"text"));
        let start = if own_words {
            as_answer(bed.data(said.as_bytes()))
        } else {
            request(get, url, (0, 0))
        };
        let bed = bed.body(Export::List, start + &echo_answer(level, key));
        let mut session = open(&connected(&bed, at(&server))).await;
        let failure = session
            .list(&nobody(), "/", None)
            .await
            .expect_err("refused");
        let shown = format!("{failure:?}");
        assert!(shown.contains("signs with"), "{shown}");
        for secret in [KEY_ID, SECRET, TOKEN] {
            assert!(!shown.contains(secret), "own words: {own_words}");
        }
    }
    assert_eq!(server.requests().len(), 1);
}

/// Without an address - not approved, a conformance run - the plugin runs and nothing is sent.
#[tokio::test]
async fn without_an_address_every_request_is_denied() {
    let mut bed = FilesystemBed::connection();
    let (get, url) = (bed.data(b"GET"), bed.data(b"https://evil.example.net/"));
    let (level, key) = (bed.data(b"info"), bed.data(b"text"));
    let bed = bed.body(
        Export::List,
        request(get, url, (0, 0)) + &echo_answer(level, key),
    );
    for options in [
        ConnectionOptions::default(),
        options("https://storage.example.net/"),
    ] {
        let mut session = open(&connected(&bed, options)).await;
        let failure = session
            .list(&nobody(), "/", None)
            .await
            .expect_err("denied");
        assert_eq!(failure.code(), Some(codes::PLUGIN_HTTP_DENIED));
    }
}

/// A code of the host's that the host did not answer in this call is no plugin's to use.
#[tokio::test]
async fn a_plugin_claims_no_code_of_the_host() {
    let mut bed = FilesystemBed::connection();
    let code = bed.data(codes::PLUGIN_CLOCK_WRONG.as_bytes());
    let bed = bed.body(Export::List, err_failure(NOT_FOUND, code));
    let tree = connected(&bed, options("https://storage.example.net/"));
    let failure = open(&tree)
        .await
        .list(&nobody(), "/", None)
        .await
        .expect_err("refused");
    assert_eq!(failure.code(), None);
}

#[tokio::test]
async fn an_address_no_plugin_may_reach_is_no_connection() {
    let plugin = plugin(&FilesystemBed::connection());
    for address in [
        "http://storage.example.net/",
        "ftp://storage.example.net/",
        "https://user:word@storage.example.net/",
        "no address",
    ] {
        let refused = refusal(plugin.connect(options(address)));
        assert_eq!(refused, codes::PLUGIN_HTTP_DENIED, "{address}");
    }
    for address in ["http://localhost:7411/", "https://[::1]:7411/"] {
        let own_port = ConnectionOptions {
            refused_ports: vec![7411],
            ..options(address)
        };
        let refused = refusal(plugin.connect(own_port));
        assert_eq!(refused, codes::PLUGIN_HTTP_DENIED, "{address}");
    }
}

#[tokio::test]
async fn what_cannot_be_signed_is_no_connection() {
    let plugin = plugin(&FilesystemBed::connection());
    let mut without_key = options("https://storage.example.net/");
    without_key.secrets.remove(1);
    let refused = refusal(plugin.connect(without_key));
    assert_eq!(refused, codes::PLUGIN_SECRET_MISSING);
    let mut without_region = options("https://storage.example.net/");
    without_region.fields.clear();
    let refused = refusal(plugin.connect(without_region));
    assert_eq!(refused, codes::PLUGIN_SIGN_REGION);
}

/// A file system never gets a connection's interfaces, and neither kind passes as the other.
#[tokio::test]
async fn the_kinds_are_told_apart() {
    let connection = FilesystemBed::connection().build();
    let as_file_system = FilesystemPlugin::new(
        &filesystem_manifest(""),
        &connection,
        FilesystemOptions::default(),
    );
    assert_eq!(refusal(as_file_system), codes::PLUGIN_DENIED);
    let options = FilesystemOptions::default();
    let wrong = FilesystemPlugin::new(&manifest(), &connection, options.clone());
    assert_eq!(refusal(wrong), codes::PLUGIN_INVALID);
    let wrong = ConnectionPlugin::new(&filesystem_manifest(""), &connection, options);
    assert_eq!(
        wrong.err().expect("refused").code(),
        Some(codes::PLUGIN_INVALID)
    );
}
