//! A connection whose requests the host signs, against a server that checks them itself.

use std::{sync::Arc, time::Duration};

use secrecy::SecretString;
use url::Url;

use super::{
    HttpGrant,
    fake_s3::{FakeS3, KEY_ID, REGION, SECRET, Seen, TOKEN, reply},
};
use crate::{
    failure::codes,
    manifest::{Sign, parse_manifest, sign},
    test_fixtures::connection_manifest_text,
};

/// The signature the test manifest asks for: the slots `access_key`, `secret_key`,
/// `session_token`.
pub(super) fn signature() -> Sign {
    let manifest = parse_manifest(connection_manifest_text().as_bytes()).expect("a manifest");
    sign(&manifest).expect("a grant").expect("signed")
}

/// The connection's stored slots, and one the signature has no part in.
fn slots(token: bool) -> Vec<(String, SecretString)> {
    let mut slots = vec![
        ("access_key".to_owned(), SecretString::from(KEY_ID)),
        ("other".to_owned(), SecretString::from("canary-other-5521")),
        ("secret_key".to_owned(), SecretString::from(SECRET)),
    ];
    if token {
        slots.push(("session_token".to_owned(), SecretString::from(TOKEN)));
    }
    slots
}

pub(super) fn grant(port: u16, token: bool) -> HttpGrant {
    let address = Url::parse(&format!("http://127.0.0.1:{port}/")).expect("an address");
    HttpGrant::connection(
        &address,
        slots(token),
        Some((&signature(), REGION)),
        None,
        64 * 1024,
        Duration::from_secs(5),
    )
    .expect("a grant")
}

fn header(name: &str, value: &str) -> (String, String) {
    (name.to_owned(), value.to_owned())
}

/// The failure code of a `GET` with `headers` to a port nothing listens on: refused before that.
async fn refused(headers: &[(String, String)]) -> String {
    let failure = grant(9, true)
        .request("GET", "/bucket/key", headers, vec![])
        .await
        .expect_err("refused");
    failure.code().unwrap_or_default().to_owned()
}

/// What goes over the wire is what was signed: the server gets each path in its canonical form and
/// comes to the same signature.
#[tokio::test]
async fn a_path_is_sent_exactly_as_it_was_signed() {
    let server = FakeS3::verifying().await;
    let grant = grant(server.port, false);
    let paths = [
        ("/bucket/a b.txt", "/bucket/a%20b.txt"),
        ("/bucket/a%20b.txt", "/bucket/a%20b.txt"),
        ("/bucket/a+b", "/bucket/a%2Bb"),
        ("/bucket/100%25", "/bucket/100%25"),
        ("/bucket/a%2520b", "/bucket/a%2520b"),
        (
            "/bucket/\u{e4}\u{f6}\u{fc}\u{df}",
            "/bucket/%C3%A4%C3%B6%C3%BC%C3%9F",
        ),
        ("/bucket/a//b//", "/bucket/a//b//"),
        ("/bucket/'()*!~", "/bucket/%27%28%29%2A%21~"),
        (
            "/bucket?prefix=a b/\u{e4}+&list-type=2&delimiter=/",
            "/bucket?delimiter=%2F&list-type=2&prefix=a%20b%2F%C3%A4%2B",
        ),
        ("/bucket/key?uploads", "/bucket/key?uploads="),
    ];
    for (path, _) in paths {
        let answer = grant
            .request("GET", path, &[], vec![])
            .await
            .unwrap_or_else(|failure| panic!("{path}: {failure:?}"));
        let text = String::from_utf8_lossy(&answer.body).into_owned();
        assert_eq!(answer.status, 200, "{path}: {text}");
    }
    let sent: Vec<String> = server
        .requests()
        .into_iter()
        .map(|seen| seen.target)
        .collect();
    assert_eq!(sent, paths.map(|(_, sent)| sent));
}

/// Every method, a body, a token, and the plugin's own `x-amz-*` headers among the signed ones,
/// whatever their case and their spaces.
#[tokio::test]
async fn the_plugins_amz_headers_are_signed_with_the_hosts() {
    let server = FakeS3::verifying().await;
    let grant = grant(server.port, true);
    let headers = [
        header("X-Amz-Copy-Source", "/bucket/a%20b"),
        header("x-amz-meta-note", "  two   words "),
        header("Content-Type", "text/plain"),
        header("If-None-Match", "*"),
    ];
    for method in ["PUT", "POST", "DELETE", "HEAD", "PATCH"] {
        let answer = grant
            .request(method, "/bucket/key", &headers, b"contents".to_vec())
            .await
            .expect("an answer");
        assert_eq!(answer.status, 200, "{method}");
    }
    let seen = &server.requests()[0];
    assert_eq!(seen.body, b"contents");
    assert_eq!(seen.header("x-amz-security-token"), Some(TOKEN));
    assert_eq!(seen.header("x-amz-meta-note"), Some("two words"));
    assert_eq!(seen.header("if-none-match"), Some("*"));
    assert_eq!(
        seen.authorization("SignedHeaders"),
        Some(
            "content-type;host;x-amz-content-sha256;x-amz-copy-source;x-amz-date;\
             x-amz-meta-note;x-amz-security-token"
        )
    );
}

/// The headers the host sets, in any case, alone and twice; and any header twice.
#[tokio::test]
async fn a_header_the_host_sets_is_refused() {
    for name in [
        "Host",
        "Authorization",
        "aUTHORIZATION",
        "X-Amz-Date",
        "x-amz-content-SHA256",
        "X-AMZ-SECURITY-TOKEN",
        "Content-Length",
        "Transfer-Encoding",
    ] {
        let once = [header(name, "1")];
        assert_eq!(refused(&once).await, codes::PLUGIN_BAD_OUTPUT, "{name}");
        let twice = [header(name, "1"), header(&name.to_lowercase(), "1")];
        assert_eq!(refused(&twice).await, codes::PLUGIN_BAD_OUTPUT, "{name}");
    }
    let twice = [
        header("x-amz-copy-source", "/bucket/a"),
        header("X-Amz-Copy-Source", "/bucket/b"),
    ];
    assert_eq!(refused(&twice).await, codes::PLUGIN_BAD_OUTPUT);
}

/// A slot of the signature is filled into no marker; another slot of the connection is.
#[tokio::test]
async fn a_slot_of_the_signature_is_filled_into_no_marker() {
    for slot in ["access_key", "secret_key", "session_token"] {
        for name in ["x-amz-meta-note", "x-note"] {
            let marker = [header(name, &format!("a {{{{secret:{slot}}}}}"))];
            assert_eq!(
                refused(&marker).await,
                codes::PLUGIN_SECRET_TARGET_NOT_ALLOWED,
                "{slot} in {name}"
            );
        }
        let mixed = [header(
            "x-note",
            &format!("{{{{secret:other}}}}{{{{secret:{slot}}}}}"),
        )];
        assert_eq!(
            refused(&mixed).await,
            codes::PLUGIN_SECRET_TARGET_NOT_ALLOWED
        );
    }
    let server = FakeS3::verifying().await;
    let other = [header("x-amz-meta-note", "{{secret:other}}")];
    let answer = grant(server.port, false)
        .request("GET", "/bucket", &other, vec![])
        .await
        .expect("an answer");
    assert_eq!(answer.status, 200);
    assert_eq!(
        server.requests()[0].header("x-amz-meta-note"),
        Some("canary-other-5521")
    );
}

/// Another server, another scheme, an address the parser would change: nothing is sent.
#[tokio::test]
async fn only_the_entered_server_gets_a_signed_request() {
    let server = FakeS3::verifying().await;
    let grant = grant(server.port, false);
    for (url, code) in [
        ("https://evil.example.net/bucket", codes::PLUGIN_HTTP_DENIED),
        ("//evil.example.net/bucket", codes::PLUGIN_HTTP_DENIED),
        ("http://127.0.0.1:1/bucket", codes::PLUGIN_HTTP_DENIED),
        ("http://user@127.0.0.1/bucket", codes::PLUGIN_HTTP_DENIED),
        ("/bucket/../other", codes::PLUGIN_BAD_OUTPUT),
        ("/bucket/./key", codes::PLUGIN_BAD_OUTPUT),
        ("/bucket/100%", codes::PLUGIN_BAD_OUTPUT),
    ] {
        let failure = grant.request("GET", url, &[], vec![]).await.expect_err(url);
        assert_eq!(failure.code(), Some(code), "{url}");
    }
    assert!(server.requests().is_empty());
}

/// A redirect is the answer: the signature goes nowhere else.
#[tokio::test]
async fn a_redirect_of_a_signed_request_is_not_followed() {
    let elsewhere = FakeS3::verifying().await;
    let location = format!("Location: http://127.0.0.1:{}/bucket\r\n", elsewhere.port);
    let server = FakeS3::start(move |_| reply("307 Temporary Redirect", &location, b"")).await;
    let answer = grant(server.port, false)
        .request("GET", "/bucket", &[], vec![])
        .await
        .expect("an answer");
    assert_eq!(answer.status, 307);
    assert!(elsewhere.requests().is_empty());
}

/// What S3 answers to a wrong signature, with everything it knows: plain, as XML, in an address
/// and as rows of bytes.
fn tell_all(seen: &Seen) -> Vec<u8> {
    let signature = seen.authorization("Signature").expect("a signature");
    let bytes = |text: &str| {
        let pairs: Vec<String> = text.bytes().map(|byte| format!("{byte:02x}")).collect();
        pairs.join(" ")
    };
    let body = format!(
        "<Error><Code>SignatureDoesNotMatch</Code><AWSAccessKeyId>{KEY_ID}</AWSAccessKeyId>\
         <SignatureProvided>{signature}</SignatureProvided><Token>{}</Token>\
         <CanonicalRequest>x-amz-security-token:{TOKEN}</CanonicalRequest>\
         <CanonicalRequestBytes>{} {}</CanonicalRequestBytes>\
         <Url>?key={KEY_ID}&amp;secret={}</Url><Secret>{SECRET}</Secret></Error>",
        TOKEN.replace('/', "&#x2F;").replace('=', "&#61;"),
        bytes(TOKEN),
        bytes(signature),
        SECRET.replace('/', "%2F").replace('+', "%2b"),
    );
    let headers = format!(
        "X-Echo: {}\r\nX-Key: {KEY_ID}\r\n",
        seen.header("authorization").expect("signed")
    );
    reply("403 Forbidden", &headers, body.as_bytes())
}

fn assert_clean(text: &str, signature: &str) {
    let spelled = |value: &str| {
        let pairs: Vec<String> = value.bytes().map(|byte| format!("{byte:02x}")).collect();
        pairs.join(" ")
    };
    for value in [KEY_ID, SECRET, TOKEN, signature] {
        assert!(!text.contains(value), "{value} in {text}");
        assert!(!text.contains(&spelled(value)), "{value} in {text}");
    }
    // The readable halves of the escaped forms.
    for part in ["secret%2bkey5521", "token+5521", "canary&#x2F;"] {
        assert!(!text.contains(part), "{part} in {text}");
    }
}

/// Neither key nor signature reaches the plugin, whatever the server repeats, and neither does a
/// log line or a failure that quotes it.
#[tokio::test]
async fn what_a_server_repeats_is_masked() {
    let server = FakeS3::start(tell_all).await;
    let grant = grant(server.port, true);
    let answer = grant
        .request("GET", "/bucket", &[], vec![])
        .await
        .expect("an answer");
    let seen = server.requests().remove(0);
    let signature = seen.authorization("Signature").expect("signed").to_owned();
    assert_eq!(answer.status, 403);
    let body = String::from_utf8(answer.body).expect("text");
    assert!(
        body.contains("<Code>SignatureDoesNotMatch</Code>"),
        "{body}"
    );
    assert!(body.contains("<AWSAccessKeyId>[redacted]</AWSAccessKeyId>"));
    assert_clean(&body, &signature);
    assert!(answer.headers.iter().any(|(name, _)| name == "x-echo"));
    for (name, value) in &answer.headers {
        assert_clean(&format!("{name}: {value}"), &signature);
    }
    let whole = String::from_utf8(tell_all(&seen)).expect("text");
    assert_clean(&grant.mask(&whole), &signature);
}

/// A name that holds the letters of the key id stays what it is in an answer that succeeded, and
/// everything that is a secret is masked there as well; an error sent after a `200` is one.
#[tokio::test]
async fn the_key_id_is_masked_only_where_a_request_was_refused() {
    let server = FakeS3::start(|seen| {
        let signature = seen.authorization("Signature").expect("a signature");
        let told = format!("<Key>{KEY_ID}-2026.tar</Key><X>{SECRET} {TOKEN} {signature}</X>");
        let body = match seen.target.as_str() {
            "/bucket/list" => format!("<?xml version=\"1.0\"?>\n<ListBucketResult>{told}"),
            "/bucket/copy" => format!("  <?xml version=\"1.0\"?>\n<Error>{told}</Error>"),
            _ => format!("<Error/>{told}"),
        };
        let headers = format!("X-Name: {KEY_ID}.tar\r\nX-Echo: {SECRET}\r\n");
        reply("200 OK", &headers, body.as_bytes())
    })
    .await;
    let grant = grant(server.port, true);
    for (path, name) in [
        ("/bucket/list", KEY_ID),
        ("/bucket/copy", "[redacted]"),
        ("/bucket/other", "[redacted]"),
    ] {
        let answer = grant
            .request("GET", path, &[], vec![])
            .await
            .expect("an answer");
        let body = String::from_utf8(answer.body).expect("text");
        assert!(
            body.contains(&format!("<Key>{name}-2026.tar</Key>")),
            "{body}"
        );
        assert!(
            body.contains("<X>[redacted] [redacted] [redacted]</X>"),
            "{body}"
        );
        assert!(
            answer
                .headers
                .contains(&header("x-name", &format!("{name}.tar")))
        );
        assert!(answer.headers.contains(&header("x-echo", "[redacted]")));
    }
    // What a plugin says itself is masked as before.
    assert_eq!(grant.mask(KEY_ID), "[redacted]");
}

/// A connection without `sign` masks its slots in the answers too.
#[tokio::test]
async fn an_unsigned_connection_masks_its_slots() {
    let server = FakeS3::start(|seen| {
        let sent = seen.header("x-api-key").unwrap_or_default().to_owned();
        reply("200 OK", &format!("X-Echo: {sent}\r\n"), sent.as_bytes())
    })
    .await;
    let address = Url::parse(&format!("http://127.0.0.1:{}/", server.port)).expect("an address");
    let grant = HttpGrant::connection(
        &address,
        slots(false),
        None,
        None,
        1024,
        Duration::from_secs(5),
    )
    .expect("a grant");
    let marker = [header("X-Api-Key", "{{secret:other}}")];
    let answer = grant
        .request("GET", "/api", &marker, vec![])
        .await
        .expect("an answer");
    let seen = server.requests().remove(0);
    assert_eq!(seen.header("x-api-key"), Some("canary-other-5521"));
    assert_eq!(seen.header("authorization"), None);
    assert_eq!(answer.body, b"[redacted]");
    assert!(answer.headers.contains(&header("x-echo", "[redacted]")));
}

/// A wrong clock is told apart from a wrong key: by the code S3 names, and by the server's own
/// time where there is no text; a plain refusal stays an answer.
#[tokio::test]
async fn a_wrong_clock_has_a_code_of_its_own() {
    let named: &[u8] = b"<Error><Code>RequestTimeTooSkewed</Code></Error>";
    let refusals: [(&str, &str, &[u8]); 3] = [
        ("403 Forbidden", "", named),
        (
            "403 Forbidden",
            "Date: Fri, 24 May 2013 00:00:00 GMT\r\n",
            b"",
        ),
        (
            "400 Bad Request",
            "Date: Fri, 24 May 2013 00:00:00 GMT\r\n",
            b"x",
        ),
    ];
    for (status, headers, body) in refusals {
        let server = FakeS3::start(move |_| reply(status, headers, body)).await;
        let failure = grant(server.port, false)
            .request("GET", "/bucket", &[], vec![])
            .await
            .expect_err("a wrong clock");
        assert_eq!(failure.code(), Some(codes::PLUGIN_CLOCK_WRONG), "{status}");
    }
    let denied: &[u8] = b"<Error><Code>AccessDenied</Code><Key>RequestTimeTooSkewed</Key></Error>";
    let answers: [(&str, &str, &[u8]); 3] = [
        ("403 Forbidden", "", denied),
        (
            "404 Not Found",
            "Date: Fri, 24 May 2013 00:00:00 GMT\r\n",
            b"",
        ),
        ("200 OK", "", named),
    ];
    for (status, headers, body) in answers {
        let server = FakeS3::start(move |_| reply(status, headers, body)).await;
        let answer = grant(server.port, false)
            .request("GET", "/bucket", &[], vec![])
            .await
            .expect("an answer");
        assert!(status.starts_with(&answer.status.to_string()), "{status}");
    }
}

/// No key, no request: a missing slot and a region that is none are said when the grant is made.
#[test]
fn a_connection_without_its_keys_gets_no_grant() {
    let address = Url::parse("https://s3.example.net/").expect("an address");
    let made = |secrets: Vec<(String, SecretString)>, region: &str| {
        HttpGrant::connection(
            &address,
            secrets,
            Some((&signature(), region)),
            None,
            1024,
            Duration::from_secs(5),
        )
        .err()
        .and_then(|failure| failure.code().map(str::to_owned))
    };
    assert_eq!(made(slots(false), REGION), None);
    assert_eq!(made(slots(true), " eu-test-1 "), None);
    for missing in ["access_key", "secret_key"] {
        let mut without = slots(true);
        without.retain(|(slot, _)| slot != missing);
        assert_eq!(
            made(without, REGION).as_deref(),
            Some(codes::PLUGIN_SECRET_MISSING)
        );
        let mut empty = slots(true);
        for (slot, value) in &mut empty {
            if slot == missing {
                *value = SecretString::from("");
            }
        }
        assert_eq!(
            made(empty, REGION).as_deref(),
            Some(codes::PLUGIN_SECRET_MISSING)
        );
    }
    for region in ["", "eu/west", "eu west", "eu\n", "\u{e4}"] {
        let code = made(slots(false), region);
        let expected = (region != "eu\n").then_some(codes::PLUGIN_SIGN_REGION);
        assert_eq!(code.as_deref(), expected, "{region:?}");
    }
}

/// More than one request at a time through one grant: each its own signature, none left unmasked.
#[tokio::test]
async fn requests_side_by_side_are_each_signed() {
    let server = FakeS3::verifying().await;
    let grant = Arc::new(grant(server.port, false));
    let running: Vec<_> = (0..24)
        .map(|index| {
            let grant = Arc::clone(&grant);
            tokio::spawn(async move {
                let path = format!("/bucket/{index}");
                grant.request("GET", &path, &[], vec![]).await
            })
        })
        .collect();
    for task in running {
        let answer = task.await.expect("a task").expect("an answer");
        assert_eq!(answer.status, 200);
    }
}
